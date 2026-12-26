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
    let mut keys = Keys::default();
    let mut source: Option<capture::Source> = None;
    for (step, [width, height]) in [[680, 470], [829, 566]].into_iter().enumerate() {
        win.hide();
        unsafe {
            if SetWindowPos(
                test.0,
                HWND_TOPMOST,
                60,
                60,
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
            source = Some(capture::Source::open(
                &windows::Graphics::Capture::GraphicsCaptureItem::CreateFromVisual(&chart.root)?,
            )?);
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
        let valid = |v: [u8; 3]| {
            v[1] > 140 && v[2].abs_diff(168) <= 2 && if step == 0 { v[0] < 105 } else { v[0] > 140 }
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
                    0.51,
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
        let point = POINT {
            x: area.origin[0] + 100,
            y: area.origin[1] + 100,
        };
        let through = unsafe { WindowFromPoint(point) == test.0 };
        eprintln!(
            "WGC={} presented={presented} contrast={:?} click_through={through}",
            source.is_some(),
            lens.measured
        );
        if presented < 4 || !through || !lens.measured.is_some_and(valid) {
            return Err("synthetic window round trip failed".into());
        }
    }
    win.hide();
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
