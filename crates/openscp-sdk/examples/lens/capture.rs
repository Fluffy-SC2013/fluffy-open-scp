//! Windows supplies BGRA8 or linear FP16. Copy only the selected window's
//! client pixels into a reusable staging texture, never to disk.
use super::{Area, Result};
use windows::{
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
    },
    core::{Interface, factory},
};
const BGRA: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
pub struct Source {
    format: DirectXPixelFormat,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    winrt: IDirect3DDevice,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    size: SizeInt32,
    staging: Option<([u32; 2], ID3D11Texture2D)>,
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
impl Source {
    pub fn window(
        hwnd: windows_sys::Win32::Foundation::HWND,
    ) -> windows::core::Result<GraphicsCaptureItem> {
        let api = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: CreateForWindow validates the HWND. The caller provides
        // either the foreground game window or our own synthetic test window.
        unsafe { api.CreateForWindow(HWND(hwnd)) }
    }
    pub fn choose(
        owner: &super::Window,
        hwnd: windows_sys::Win32::Foundation::HWND,
        keys: &mut super::Keys,
    ) -> Result<GraphicsCaptureItem> {
        use super::tr;
        use windows::Win32::UI::Shell::IInitializeWithWindow;
        match Self::window(hwnd) {
            Ok(item) => return Ok(item),
            Err(e) if e.code() == windows::Win32::Foundation::E_ACCESSDENIED => {
                eprintln!("CreateForWindow · {e}")
            }
            Err(e) => return Err(e.into()),
        }
        eprintln!(
            "{}",
            tr(
                "请在系统选择器中选择 SimCity 窗口。",
                "Select the SimCity window in the system picker."
            )
        );
        let picker = GraphicsCapturePicker::new()?;
        let init: IInitializeWithWindow = picker.cast()?;
        unsafe {
            init.Initialize(HWND(owner.0))?;
        }
        let operation = picker.PickSingleItemAsync()?;
        while operation.Status()?.0 == 0 {
            if !keys.pump() {
                operation.Cancel()?;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let item = operation.GetResults()?;
        let mut title = [0u16; 256];
        let n = unsafe { super::GetWindowTextW(hwnd, title.as_mut_ptr(), 256) } as usize;
        if n == 0 || item.DisplayName()?.to_string_lossy() != String::from_utf16_lossy(&title[..n])
        {
            return Err(tr(
                "仅接受当前 SimCity 窗口。",
                "Select only the current SimCity window.",
            )
            .into());
        }
        Ok(item)
    }
    pub fn open(item: &GraphicsCaptureItem) -> Result<Self> {
        Self::open_format(item, false)
    }
    pub fn open_format(item: &GraphicsCaptureItem, hdr: bool) -> Result<Self> {
        let format = if hdr {
            DirectXPixelFormat::R16G16B16A16Float
        } else {
            BGRA
        };
        let size = item.Size()?;
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device = device.unwrap();
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()? };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, format, 2, size)?;
        let session = pool
            .CreateCaptureSession(item)
            .map_err(|e| format!("CreateCaptureSession · {e}"))?;
        session
            .SetIsCursorCaptureEnabled(false)
            .map_err(|e| format!("SetIsCursorCaptureEnabled · {e}"))?;
        session
            .StartCapture()
            .map_err(|e| format!("StartCapture · {e}"))?;
        Ok(Self {
            format,
            session,
            pool,
            winrt,
            device,
            context: context.unwrap(),
            size,
            staging: None,
        })
    }
    pub fn read(&mut self, area: Area, upload: impl FnOnce(&[u8], u32)) -> Result<bool> {
        let Ok(mut frame) = self.pool.TryGetNextFrame() else {
            return Ok(false);
        };
        // Discard the older buffer when presentation is behind.
        if let Ok(newer) = self.pool.TryGetNextFrame() {
            frame.Close()?;
            frame = newer;
        }
        let size = frame.ContentSize()?;
        if size != self.size {
            frame.Close()?;
            if size.Width > 0 && size.Height > 0 {
                self.pool.Recreate(&self.winrt, self.format, 2, size)?;
                self.size = size;
            }
            return Ok(false);
        }
        let [width, height] = area.size;
        let Some([left, top]) = area.crop([size.Width, size.Height]) else {
            return Ok(false);
        };
        let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: source is the frame's live DXGI texture. Copy uses an
        // in-bounds box and maps only our exact-size read-only staging copy.
        unsafe {
            let src: ID3D11Texture2D = surface.GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            src.GetDesc(&mut desc);
            let (expected, bpp) = if self.format == BGRA {
                (DXGI_FORMAT_B8G8R8A8_UNORM, 4)
            } else {
                (DXGI_FORMAT_R16G16B16A16_FLOAT, 8)
            };
            if desc.Format != expected || left + width > desc.Width || top + height > desc.Height {
                return Ok(false);
            }
            if self.staging.as_ref().map(|p| p.0) != Some(area.size) {
                let mut dst = None;
                self.device.CreateTexture2D(
                    &D3D11_TEXTURE2D_DESC {
                        Width: width,
                        Height: height,
                        MipLevels: 1,
                        ArraySize: 1,
                        Format: desc.Format,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Usage: D3D11_USAGE_STAGING,
                        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                        ..Default::default()
                    },
                    None,
                    Some(&mut dst),
                )?;
                self.staging = Some((area.size, dst.unwrap()));
            }
            let dst = &self.staging.as_ref().unwrap().1;
            let rect = D3D11_BOX {
                left,
                top,
                front: 0,
                right: left + width,
                bottom: top + height,
                back: 1,
            };
            self.context
                .CopySubresourceRegion(dst, 0, 0, 0, 0, &src, 0, Some(&rect));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let len = mapped.RowPitch as usize * (height - 1) as usize + width as usize * bpp;
            upload(
                std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len),
                mapped.RowPitch,
            );
            self.context.Unmap(dst, 0);
        }
        frame.Close()?;
        Ok(true)
    }
}
