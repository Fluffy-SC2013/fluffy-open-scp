//! Own a window on the calling thread. Delay destruction until the surface drops.
use openscp_sdk::native_render::wgpu::*;
use std::{io, num::NonZeroIsize, ptr::null_mut};
use windows_sys::{
    Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    core::w,
};
pub struct Window(HWND);
#[derive(Default)]
pub struct Controls {
    pub paused: bool,
    pub click: Option<[u32; 2]>,
    pub changed: bool,
    drag: Option<[i32; 2]>,
    pan: [f32; 2],
    stops: i32,
}
impl Controls {
    fn handle(&mut self, message: u32, w: usize, l: isize) {
        let xy = [l as i16 as i32, (l >> 16) as i16 as i32];
        match message {
            WM_LBUTTONDOWN => self.click = Some(xy.map(|v| v as u32)),
            WM_RBUTTONDOWN => self.drag = Some(xy),
            WM_RBUTTONUP | WM_KILLFOCUS => self.drag = None,
            WM_MOUSEMOVE if w & 2 != 0 => {
                if let Some(prev) = self.drag.replace(xy) {
                    for i in 0..2 {
                        self.pan[i] += (xy[i] - prev[i]) as f32;
                    }
                    self.changed |= prev != xy;
                }
            }
            WM_MOUSEMOVE => self.drag = None,
            WM_MOUSEWHEEL => {
                let next = (self.stops + (w >> 16) as i16 as i32).clamp(-480, 2880);
                let scale = 2f32.powf((next - self.stops) as f32 / 480.);
                self.pan = self.pan.map(|v| v * scale);
                self.changed |= next != self.stops;
                self.stops = next;
            }
            WM_KEYDOWN if l & (1 << 30) == 0 => match w {
                0x20 => self.paused = !self.paused,
                0x24 => {
                    self.stops = 0;
                    self.pan = [0.; 2];
                    self.changed = true;
                }
                _ => {}
            },
            _ => {}
        }
    }
    // Offset in clip space, including perspective cameras supplied by the stream.
    pub fn camera(&self, mut base: [f32; 16], [w, h]: [u32; 2]) -> [f32; 16] {
        let zoom = 2f32.powf(self.stops as f32 / 480.);
        for col in base.chunks_exact_mut(4) {
            col[0] = col[0] * zoom + 2. * self.pan[0] / w as f32 * col[3];
            col[1] = col[1] * zoom - 2. * self.pan[1] / h as f32 * col[3];
        }
        base
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: this callback receives a live window from user32.
    unsafe {
        if msg == WM_CLOSE {
            PostQuitMessage(0);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}
impl Window {
    pub fn new(client: Option<[i32; 2]>) -> io::Result<Self> {
        // SAFETY: the process owns this class and the thread pumps its messages.
        unsafe {
            windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
                windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            );
            let module = GetModuleHandleW(null_mut());
            let name = w!("OpenSCP.City.Preview");
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                lpszClassName: name,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(io::Error::last_os_error());
            }
            // A borderless benchmark window preserves the physical game client size.
            let (style, x, y, [w, h]) = match client {
                Some(size) => (WS_POPUP, 0, 0, size),
                None => (WS_OVERLAPPEDWINDOW, 40, 40, [960, 540]),
            };
            let hwnd = CreateWindowExW(
                0,
                name,
                w!("OpenSCP"),
                style,
                x,
                y,
                w,
                h,
                null_mut(),
                null_mut(),
                module,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(hwnd))
        }
    }
    pub fn rates(&self, geometry: f64, presents: f64, fxaa: bool) {
        let filter = if fxaa { " · FXAA" } else { "" };
        let title: Vec<u16> =
            format!("OpenSCP{filter} · 3D {geometry:.1} FPS · Present {presents:.1}/s")
                .encode_utf16()
                .chain([0])
                .collect();
        // SAFETY: the window is owned here and the terminated buffer lives through the call.
        unsafe {
            SetWindowTextW(self.0, title.as_ptr());
        }
    }
    pub fn handle(&self) -> HWND {
        self.0
    }
    pub fn surface<'a>(&'a self, gpu: &Instance) -> Result<Surface<'a>, CreateSurfaceError> {
        let mut handle = rwh::Win32WindowHandle::new(NonZeroIsize::new(self.0 as isize).unwrap());
        // SAFETY: the surface borrows the owned HWND. WM_CLOSE defers destruction.
        unsafe {
            handle.hinstance = NonZeroIsize::new(GetModuleHandleW(null_mut()) as isize);
            gpu.create_surface_unsafe(SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(rwh::WindowsDisplayHandle::new().into()),
                raw_window_handle: handle.into(),
            })
        }
    }
    pub fn show(&self) {
        // SAFETY: only this owned window is shown. Leave user focus untouched.
        unsafe {
            ShowWindow(self.0, SW_SHOWNOACTIVATE);
        }
    }
    /// Exercise only our own window, without activating it.
    pub fn exercise(&self, step: u32) -> io::Result<()> {
        // SAFETY: the owning thread calls this before destroying the window.
        unsafe {
            match step {
                1 => {
                    if SetWindowPos(
                        self.0,
                        null_mut(),
                        0,
                        0,
                        800,
                        480,
                        SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER,
                    ) == 0
                    {
                        return Err(io::Error::last_os_error());
                    }
                }
                2 => {
                    ShowWindow(self.0, SW_SHOWMINNOACTIVE);
                }
                3 => {
                    ShowWindow(self.0, SW_SHOWNOACTIVATE);
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn poll(&self, controls: &mut Controls) -> io::Result<Option<[u32; 2]>> {
        self.poll_with(|msg, w, l| controls.handle(msg, w, l))
    }
    pub fn poll_with(
        &self,
        mut handle: impl FnMut(u32, usize, isize),
    ) -> io::Result<Option<[u32; 2]>> {
        // SAFETY: all buffers are local and this is the owning GUI thread.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(None);
                }
                if msg.hwnd == self.0 {
                    handle(msg.message, msg.wParam, msg.lParam);
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let mut r = RECT::default();
            if GetClientRect(self.0, &mut r) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some([r.right as u32, r.bottom as u32]))
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the borrowed surface has already been released.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_zoom_resize_and_reset_preserve_clip_depth() {
        let mut c = Controls::default();
        let mut base = [0.; 16];
        base[0] = 1.;
        base[5] = 1.;
        base[10] = 0.5;
        base[11] = 0.25;
        base[15] = 1.;
        c.handle(WM_RBUTTONDOWN, 2, 0);
        c.handle(WM_MOUSEMOVE, 2, (10 << 16) | 20);
        c.handle(WM_RBUTTONUP, 0, 0);
        c.handle(WM_MOUSEWHEEL, 480 << 16, 0);
        let m = c.camera(base, [160, 80]);
        assert_eq!([m[0], m[5], m[12], m[13]], [2., 2., 0.5, -0.5]);
        assert_eq!(&m[8..12], &[0.125, -0.125, 0.5, 0.25]);
        assert_eq!(c.camera(base, [320, 160])[12], 0.25);
        c.handle(WM_KEYDOWN, 0x24, 0);
        assert_eq!(c.camera(base, [160, 80]), base);
    }

    #[test]
    fn pause_ignores_repeat_and_keeps_picking() {
        let mut c = Controls::default();
        c.handle(WM_KEYDOWN, 0x20, 0);
        c.handle(WM_KEYDOWN, 0x20, 1 << 30);
        c.handle(WM_LBUTTONDOWN, 1, (5 << 16) | 6);
        assert!(c.paused);
        assert_eq!(c.click.take(), Some([6, 5]));
        c.handle(WM_KEYDOWN, 0x20, 0);
        assert!(!c.paused);
    }
}
