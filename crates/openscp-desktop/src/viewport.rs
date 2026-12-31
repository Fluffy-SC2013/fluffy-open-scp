//! A child swap chain gives the editor its own depth buffer. GPUI owns all
//! pointer input. No surface readback is needed to composite a frame.
use super::{
    edit::Editor,
    gpu::{Gpu, Painter},
};
use anyhow::{Result, anyhow};
use gpui::{Bounds, Pixels, Window};
use wgpu as w;
#[cfg(windows)]
mod platform {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle};
    use windows::{
        Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
        core::w,
    };
    pub struct Child(pub HWND);
    impl Drop for Child {
        fn drop(&mut self) {
            // Only runs on GPUI's window thread, after the swap chain has dropped.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
    impl Child {
        pub fn new(window: &Window, gpu: &Gpu) -> Result<(Self, w::Surface<'static>)> {
            let RawWindowHandle::Win32(parent) = HasWindowHandle::window_handle(window)?.as_raw()
            else {
                return Err(anyhow!("viewport.window"));
            };
            // A disabled child passes hit testing to its parent, including drags.
            let child = Self(unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    None,
                    WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS,
                    0,
                    0,
                    32,
                    32,
                    Some(HWND(parent.hwnd.get() as _)),
                    None,
                    None,
                    None,
                )?
            });
            let handle =
                Win32WindowHandle::new(std::num::NonZeroIsize::new(child.0.0 as isize).unwrap());
            // SAFETY: Viewport stores the surface before the child and releases
            // both on the UI thread before the GPUI parent window closes.
            let surface = unsafe {
                gpu.instance
                    .create_surface_unsafe(w::SurfaceTargetUnsafe::RawHandle {
                        raw_display_handle: Some(
                            raw_window_handle::WindowsDisplayHandle::new().into(),
                        ),
                        raw_window_handle: RawWindowHandle::Win32(handle),
                    })?
            };
            Ok((child, surface))
        }
        // GPUI paints into the parent HWND. Clip the overlay rectangles
        // from the DX12 child so the overlay and its close target stay visible.
        pub fn clip_overlay(&self, clip: &[[i32; 6]]) -> bool {
            use windows::Win32::Graphics::Gdi::{
                CombineRgn, CreateRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
            };
            // SAFETY: the child is owned by this UI thread. Windows takes
            // ownership of the final region only when SetWindowRgn succeeds.
            unsafe {
                let Some(&[width, height, ..]) = clip.first() else {
                    return SetWindowRgn(self.0, None, true) != 0;
                };
                let visible = CreateRectRgn(0, 0, width, height);
                if visible.is_invalid() {
                    return false;
                }
                for &[_, _, x0, y0, x1, y1] in clip {
                    let toast = CreateRectRgn(x0, y0, x1, y1);
                    if toast.is_invalid() {
                        let _ = DeleteObject(visible.into());
                        return false;
                    }
                    let ok = CombineRgn(Some(visible), Some(visible), Some(toast), RGN_DIFF).0 != 0;
                    let _ = DeleteObject(toast.into());
                    if !ok {
                        let _ = DeleteObject(visible.into());
                        return false;
                    }
                }
                if SetWindowRgn(self.0, Some(visible), true) == 0 {
                    let _ = DeleteObject(visible.into());
                    return false;
                }
                true
            }
        }
        pub fn hide(&self) {
            // This child belongs to the GPUI window thread.
            unsafe {
                let _ = ShowWindow(self.0, SW_HIDE);
            }
        }
        pub fn place(&self, [x, y, w, h]: [i32; 4]) -> Result<()> {
            unsafe {
                SetWindowPos(
                    self.0,
                    None,
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
                )?;
            }
            Ok(())
        }
    }
}
#[cfg(not(windows))]
mod platform {
    use super::*;
    pub struct Child;
    impl Child {
        pub fn new(_: &Window, _: &Gpu) -> Result<(Self, w::Surface<'static>)> {
            Err(anyhow!("viewport.windows"))
        }
        pub fn hide(&self) {}
        pub fn clip_overlay(&self, _: Option<[i32; 6]>) -> bool {
            true
        }
        pub fn place(&self, _: [i32; 4]) -> Result<()> {
            Ok(())
        }
    }
}
pub struct Viewport {
    pub presented: bool,
    idle_sample: Option<usize>,
    surface: w::Surface<'static>,
    child: platform::Child,
    config: w::SurfaceConfiguration,
    rect: [i32; 4],
    overlays: Vec<Option<[i32; 6]>>,
    map_labels: Option<crate::ui::map_labels::Layer>,
    pub(crate) painter: Painter,
    gpu: Gpu,
}
impl Viewport {
    pub fn new(
        window: &Window,
        gpu: Gpu,
        ed: &mut Editor,
        prepared: Option<Painter>,
    ) -> Result<Self> {
        let (child, surface) = platform::Child::new(window, &gpu)?;
        let mut config = surface
            .get_default_config(&gpu.adapter, 1, 1)
            .ok_or_else(|| anyhow!("viewport.adapter"))?;
        if let Some(fmt) = surface
            .get_capabilities(&gpu.adapter)
            .formats
            .into_iter()
            .filter(w::TextureFormat::is_srgb)
            .max_by_key(|f| *f == w::TextureFormat::Bgra8UnormSrgb)
        {
            config.format = fmt
        }
        config.present_mode = w::PresentMode::AutoVsync;
        let painter = if let Some(painter) = prepared.filter(|p| p.format() == config.format) {
            painter
        } else {
            // A fresh project scene requests its own visible tiles.
            ed.dirty = ed
                .map()
                .is_none()
                .then(|| crate::edit::Rect::full(ed.doc.size));
            ed.geometry_dirty = true;
            Painter::new(&gpu, config.format, ed)?
        };
        Ok(Self {
            surface,
            child,
            config,
            presented: false,
            idle_sample: None,
            rect: [0; 4],
            overlays: Vec::new(),
            map_labels: None,
            painter,
            gpu,
        })
    }
    /// Retain the document's uploaded textures and geometry when a tab is hidden.
    pub fn overlay(&mut self, bounds: Option<Bounds<Pixels>>, scale: f32) {
        self.layer(0, bounds, scale)
    }
    // The controls live in the GPUI parent. Only their actual rectangles
    // (not the space between them) are excluded from the child swap chain.
    pub fn layer(&mut self, slot: usize, bounds: Option<Bounds<Pixels>>, scale: f32) {
        let clip = bounds.and_then(|r| {
            let [x, y, w, h] = self.rect;
            if x == i32::MIN {
                return None;
            }
            let [left, top, right, bottom] = [r.left(), r.top(), r.right(), r.bottom()]
                .map(|p| (f32::from(p) * scale).round() as i32);
            (left < x + w && top < y + h && right > x && bottom > y)
                .then(|| [w, h, left - x, top - y, right - x, bottom - y])
        });
        if self.overlays.len() <= slot {
            self.overlays.resize(slot + 1, None);
        }
        if self.overlays[slot] == clip {
            return;
        }
        let previous = self.overlays[slot];
        self.overlays[slot] = clip;
        let clips = self.overlays.iter().flatten().copied().collect::<Vec<_>>();
        if !self.child.clip_overlay(&clips) {
            self.overlays[slot] = previous;
        }
    }
    pub fn hide(&mut self) {
        self.child.hide();
        self.rect[0] = i32::MIN;
    }
    pub fn draw(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        editor: &mut Editor,
        map_language: Option<bool>,
    ) -> Result<()> {
        let rect = [
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        ]
        .map(|p| (f32::from(p) * window.scale_factor()).round() as i32);
        if rect[2] <= 0 || rect[3] <= 0 {
            return Ok(());
        }
        let resized = self.rect != rect;
        let dims = [self.config.width, self.config.height];
        let labels_changed = if let Some(english) = map_language {
            self.map_labels
                .get_or_insert_with(|| {
                    crate::ui::map_labels::Layer::new(&self.gpu, self.config.format)
                })
                .update(&self.gpu, editor, english)
        } else {
            self.map_labels.take().is_some()
        };
        if map_language.is_some() && editor.map_layers[1] && editor.channel == 0 {
            self.painter.tick_map_water();
            window.request_animation_frame();
        }
        let interactive = resized || labels_changed || self.painter.changed(editor, dims);
        if !interactive {
            let Some(index) = self.idle_sample else {
                return Ok(());
            };
            if index < 3 {
                self.painter.refine(&self.gpu, editor, dims, index, None)?;
                self.idle_sample = Some(index + 1);
                window.request_animation_frame();
                return Ok(());
            }
        }
        if resized {
            self.child.place(rect)?;
            if self.rect[2..] != rect[2..] {
                self.config.width = rect[2] as u32;
                self.config.height = rect[3] as u32;
                self.surface.configure(&self.gpu.device, &self.config);
            }
            self.rect = rect;
        }
        let frame = match self.surface.get_current_texture() {
            w::CurrentSurfaceTexture::Success(f) | w::CurrentSurfaceTexture::Suboptimal(f) => f,
            w::CurrentSurfaceTexture::Timeout => {
                self.rect[0] = i32::MIN;
                window.refresh();
                return Ok(());
            }
            w::CurrentSurfaceTexture::Occluded => {
                self.rect[0] = i32::MIN;
                return Ok(());
            }
            w::CurrentSurfaceTexture::Outdated | w::CurrentSurfaceTexture::Lost => {
                self.rect = [0; 4];
                window.refresh();
                return Ok(());
            }
            _ => return Err(anyhow!("viewport.surface")),
        };
        let view = frame.texture.create_view(&Default::default());
        if interactive {
            self.painter.draw(
                &self.gpu,
                editor,
                [self.config.width, self.config.height],
                &view,
            )?;
            // A drag can expose uncached tiles even after streaming went idle.
            if self.painter.map_streaming() {
                window.request_animation_frame();
            }
            // Map and raster brushes keep their exact one-sample pixel grid.
            self.idle_sample = editor.doc.has_models().then_some(0);
            if self.idle_sample.is_some() {
                window.request_animation_frame();
            }
        } else {
            self.painter
                .refine(&self.gpu, editor, dims, 3, Some(&view))?;
            self.idle_sample = None;
        }
        if let Some(labels) = &self.map_labels {
            labels.paint(
                &self.gpu,
                &view,
                editor,
                [self.config.width, self.config.height],
            );
        }
        frame.present();
        self.presented = true;
        Ok(())
    }
}
