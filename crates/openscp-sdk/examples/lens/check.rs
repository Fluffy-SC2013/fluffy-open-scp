//! Test only windows created by this example, never the game or desktop.
use super::*;
unsafe extern "system" fn paint(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_CLOSE {
            PostQuitMessage(0);
            return 0;
        }
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            let brush = CreateSolidBrush(0x3060c0);
            FillRect(dc, &r, brush);
            DeleteObject(brush);
            let ink = CreateSolidBrush(0x181818);
            for x in (0..r.right).step_by(4) {
                FillRect(
                    dc,
                    &RECT {
                        left: x,
                        right: x + 2,
                        top: 0,
                        bottom: r.bottom,
                    },
                    ink,
                );
            }
            DeleteObject(ink);
            EndPaint(hwnd, &ps);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
fn test_window() -> Result<Window> {
    unsafe {
        let name = w!("OpenSCP.Lens.Synthetic");
        let module = GetModuleHandleW(null_mut());
        let class = WNDCLASSW {
            lpfnWndProc: Some(paint),
            hInstance: module,
            lpszClassName: name,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            name,
            name,
            WS_OVERLAPPEDWINDOW,
            60,
            60,
            680,
            470,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Window(hwnd))
    }
}
fn contrast(buf: &[u8], pitch: u32, [w, h]: [u32; 2]) -> [u8; 3] {
    [h / 6, h / 2, h - 5].map(|y| {
        let start = (pitch * y + 4 * (w / 2 - 10)) as usize;
        let row = &buf[start..start + 80];
        let red = || row.iter().skip(2).step_by(4);
        red().max().unwrap() - red().min().unwrap()
    })
}
pub fn fixture() -> Result<()> {
    let test = test_window()?;
    println!("{}", test.0 as usize);
    let mut keys = Keys::default();
    let start = Instant::now();
    while keys.pump() && start.elapsed() < Duration::from_secs(22) {
        sleep(Duration::from_millis(8));
    }
    Ok(())
}
struct Fixture(HWND);
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.0, WM_CLOSE, 0, 0);
        }
    }
}
pub fn run(win: &Window, lens: &mut gpu::Lens) -> Result<()> {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    let check_capture = std::env::args().nth(1).as_deref() == Some("--check-window");
    #[cfg(feature = "window-preview-test")]
    let visual = if !check_capture {
        Some(Chart::new()?)
    } else {
        None
    };
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--fixture")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let line = io::BufReader::new(child.stdout.take().unwrap())
        .lines()
        .next()
        .ok_or("fixture")??;
    let hwnd = line.parse::<usize>()? as HWND;
    if pid(hwnd) != child.id() {
        return Err("fixture window mismatch".into());
    }
    let test = Fixture(hwnd);
    lens.verify_lights()?;
    let mut keys = Keys::default();
    let mut source: Option<capture::Source> = None;
    let mut obscured = false;
    for (step, [width, height]) in [[680, 470], [829, 566]].into_iter().enumerate() {
        win.hide();
        unsafe {
            if SetWindowPos(
                test.0,
                HWND_TOPMOST,
                (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            InvalidateRect(test.0, null_mut(), 1);
            UpdateWindow(test.0);
            DwmFlush();
        }
        keys.pump();
        sleep(Duration::from_millis(250));
        keys.pump();
        let area = Area::get(test.0).ok_or("no synthetic window")?;
        // Another topmost window can overlap the fixture. Check the same
        // exposed point before and after the overlay is presented.
        let point = [(50, 50), (25, 25), (75, 75), (25, 75), (75, 25)]
            .map(|(x, y)| POINT {
                x: area.origin[0] + area.size[0] as i32 * x / 100,
                y: area.origin[1] + area.size[1] as i32 * y / 100,
            })
            .into_iter()
            .find(|p| unsafe { WindowFromPoint(*p) == test.0 });
        if point.is_none() {
            obscured = true;
            let mut cloak = 0u32;
            unsafe {
                DwmGetWindowAttribute(test.0, DWMWA_CLOAKED as u32, (&raw mut cloak).cast(), 4);
                eprintln!(
                    "fixture obscured before preview, visible={} cloak={cloak}",
                    IsWindowVisible(test.0)
                );
            }
        }
        eprintln!("synthetic {area:?}");
        eprintln!(
            "WGC supported={}",
            windows::Graphics::Capture::GraphicsCaptureSession::IsSupported()?
        );
        win.place(area, false)?;
        lens.resize(area.size)?;
        if check_capture && source.is_none() {
            source = Some(capture::Source::open(&capture::Source::window(test.0)?)?)
        }
        #[cfg(feature = "window-preview-test")]
        if let Some(chart) = &visual {
            // Visual capture items retain the initial content size.
            drop(source.take());
            chart.resize(area.size)?;
            let item =
                windows::Graphics::Capture::GraphicsCaptureItem::CreateFromVisual(&chart.root)?;
            if step == 0 {
                let mut fp = capture::Source::open_format(&item, true)?;
                let start = Instant::now();
                let mut valid = false;
                while keys.pump() && start.elapsed() < Duration::from_secs(3) {
                    chart.root.SetOpacity(if chart.root.Opacity()? > 0.9999 {
                        0.9998
                    } else {
                        1.
                    })?;
                    fp.read(area, |buf, pitch| {
                        let row = (pitch * 10) as usize;
                        let red =
                            |x: usize| u16::from_le_bytes([buf[row + 8 * x], buf[row + 8 * x + 1]]);
                        valid = pitch >= area.size[0] * 8 && red(2) > red(0) && red(0) > 0;
                    })?;
                    if valid {
                        break;
                    }
                    sleep(Duration::from_millis(12));
                }
                if !valid {
                    return Err("FP16 capture failed".into());
                }
                eprintln!("WGC FP16 capture OK");
            }
            source = Some(capture::Source::open(&item)?);
        }
        let pitch = area.size[0] * 4;
        let pixels: Vec<_> = (0..area.size[0] * area.size[1])
            .flat_map(|i| {
                if (i % area.size[0]) % 4 < 2 {
                    [24u8, 24, 24, 255]
                } else {
                    [48, 96, 192, 255]
                }
            })
            .collect();
        let start = Instant::now();
        let mut presented = 0;
        let valid = |v: [u8; 5]| {
            v[1] > 140
                && v[2].abs_diff(168) <= 2
                && [v[0], v[3], v[4]]
                    .iter()
                    .all(|&c| if step == 0 { c < 105 } else { c > 140 })
        };
        lens.measured = None;
        while keys.pump() && start.elapsed() < Duration::from_secs(6) {
            #[cfg(feature = "window-preview-test")]
            if let Some(chart) = &visual {
                chart.root.SetOpacity(if chart.root.Opacity()? > 0.9999 {
                    0.9998
                } else {
                    1.
                })?;
            }
            unsafe {
                InvalidateRect(test.0, null_mut(), 0);
            }
            let mut raw = [0; 3];
            let mut upload = |buf: &[u8], pitch| {
                raw = contrast(buf, pitch, area.size);
                lens.upload(buf, pitch)
            };
            if let Some(src) = &mut source {
                src.read(area, upload)?;
            } else {
                upload(&pixels, pitch)
            }
            if raw == [168; 3]
                && lens.draw(
                    if step == 0 {
                        Keys::default().strength()
                    } else {
                        0.
                    },
                    0.50,
                )?
            {
                if presented == 0 {
                    win.place(area, true)?;
                }
                presented += 1;
            }
            if presented >= 4 && lens.measured.is_some_and(valid) {
                break;
            }
            sleep(Duration::from_millis(12));
        }
        // Check the overlay itself even if another window obscures the target.
        let style = unsafe { GetWindowLongW(win.0, GWL_EXSTYLE) } as u32;
        let flags = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
        if style & flags != flags
            || unsafe { SendMessageW(win.0, WM_NCHITTEST, 0, 0) } != HTTRANSPARENT as isize
        {
            return Err("overlay intercepts input".into());
        }
        let through = point.map(|p| unsafe { WindowFromPoint(p) == test.0 });
        eprintln!(
            "WGC={} presented={presented} contrast={:?} click_through={through:?}",
            source.is_some(),
            lens.measured
        );
        if presented < 4 || through == Some(false) || !lens.measured.is_some_and(valid) {
            return Err("synthetic window round trip failed".into());
        }
        let center = lens.measured.unwrap()[1];
        if let Some(dir) = std::env::var_os("OPEN_SCP_SYNTHETIC_SHOTS") {
            let path = lens.export_png(
                std::path::Path::new(&dir),
                if step == 0 { 1. } else { 0. },
                0.5,
            )?;
            eprintln!("synthetic PNG {}", path.display());
        }
        for focus in [0.4, 0.6] {
            if !lens.draw(1., focus)? || lens.measured.unwrap()[1].abs_diff(center) > 1 {
                return Err("center changed at full blur and focus shift".into());
            }
        }
        eprintln!("center stable at both focus limits");
        if !lens.draw(0., -1.)?
            || !lens.measured.is_some_and(|v| {
                [v[0], v[1], v[3], v[4]].into_iter().all(|x| x > 140) && v[2].abs_diff(168) <= 2
            })
        {
            return Err("clear skyline contrast".into());
        }
        eprintln!("skyline {:?}", lens.measured);
    }
    win.hide();
    if obscured {
        return Err("synthetic window obscured before preview, click-through unverified".into());
    }
    Ok(())
}

// Feed our own generated WinRT visual to the real capture pool without
// requesting access to another window or requiring desktop interaction.
#[cfg(feature = "window-preview-test")]
struct Chart {
    root: windows::UI::Composition::ContainerVisual,
    compositor: windows::UI::Composition::Compositor,
    _queue: windows::System::DispatcherQueueController,
}
#[cfg(feature = "window-preview-test")]
impl Chart {
    fn new() -> Result<Self> {
        use windows::Win32::System::WinRT::*;
        let queue = unsafe {
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?
        };
        let compositor = windows::UI::Composition::Compositor::new()?;
        Ok(Self {
            root: compositor.CreateContainerVisual()?,
            compositor,
            _queue: queue,
        })
    }
    fn resize(&self, [w, h]: [u32; 2]) -> Result<()> {
        use windows::UI::Color;
        let mut size = self.root.Size()?;
        size.X = w as f32;
        size.Y = h as f32;
        self.root.SetSize(size)?;
        let list = self.root.Children()?;
        list.RemoveAll()?;
        let dark = self.compositor.CreateColorBrushWithColor(Color {
            A: 255,
            R: 24,
            G: 24,
            B: 24,
        })?;
        let light = self.compositor.CreateColorBrushWithColor(Color {
            A: 255,
            R: 192,
            G: 96,
            B: 48,
        })?;
        for x in (0..w).step_by(2) {
            let strip = self.compositor.CreateSpriteVisual()?;
            strip.SetBrush(if x % 4 == 0 { &dark } else { &light })?;
            size.X = 2.;
            strip.SetSize(size)?;
            let mut origin = strip.Offset()?;
            origin.X = x as f32;
            strip.SetOffset(origin)?;
            list.InsertAtTop(&strip)?;
        }
        Ok(())
    }
}
