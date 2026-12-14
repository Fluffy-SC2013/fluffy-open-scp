//! Own a window on the calling thread. Delay destruction until the surface drops.
use openscp_sdk::native_render::wgpu::*;
use std::{io, num::NonZeroIsize, ptr::null_mut};
use windows_sys::{
    Win32::{Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*},
    core::w,
};
pub struct Window(HWND);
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
    pub fn new() -> io::Result<Self> {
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
            let hwnd = CreateWindowExW(
                0,
                name,
                w!("OpenSCP"),
                WS_OVERLAPPEDWINDOW,
                40,
                40,
                960,
                540,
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
    pub fn poll(&self) -> io::Result<Option<[u32; 2]>> {
        // SAFETY: all buffers are local and this is the owning GUI thread.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return Ok(None);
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
