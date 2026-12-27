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
const RING_SLOTS: usize = 3;

#[derive(Clone, Copy, Default, Debug)]
pub struct ReadTiming {
    pub copy_us: u64,
    pub map_us: u64,
    pub dropped_wgc: u32,
}

struct StagingRing {
    size: [u32; 2],
    slots: [ID3D11Texture2D; RING_SLOTS],
    next_write: usize,
    pending: Option<usize>,
}

pub struct Source {
    format: DirectXPixelFormat,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    winrt: IDirect3DDevice,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    size: SizeInt32,
    ring: Option<StagingRing>,
    pub last_timing: ReadTiming,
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
            ring: None,
            last_timing: ReadTiming::default(),
        })
    }
    pub fn read(&mut self, area: Area, upload: impl FnOnce(&[u8], u32)) -> Result<bool> {
        use std::time::Instant;
        use windows::Win32::Graphics::Dxgi::DXGI_ERROR_WAS_STILL_DRAWING;

        self.last_timing = ReadTiming::default();
        let [width, height] = area.size;
        let (expected, bpp) = if self.format == BGRA {
            (DXGI_FORMAT_B8G8R8A8_UNORM, 4usize)
        } else {
            (DXGI_FORMAT_R16G16B16A16_FLOAT, 8usize)
        };

        let mut latest_frame = None;
        while let Ok(next) = self.pool.TryGetNextFrame() {
            if let Some(prev) = latest_frame.replace(next) {
                let _ = prev.Close();
                self.last_timing.dropped_wgc += 1;
            }
        }

        let mut newly_copied: Option<usize> = None;
        if let Some(frame) = latest_frame {
            let size = frame.ContentSize()?;
            if size != self.size {
                frame.Close()?;
                self.ring = None;
                if size.Width > 0 && size.Height > 0 {
                    self.pool.Recreate(&self.winrt, self.format, 2, size)?;
                    self.size = size;
                }
                return Ok(false);
            }
            let Some([left, top]) = area.crop([size.Width, size.Height]) else {
                frame.Close()?;
                return Ok(false);
            };
            let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: source is the frame's live DXGI texture. Copy uses an
            // in-bounds box into a dedicated staging slot in our 3-slot ring.
            unsafe {
                let src: ID3D11Texture2D = surface.GetInterface()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                src.GetDesc(&mut desc);
                if desc.Format != expected
                    || left + width > desc.Width
                    || top + height > desc.Height
                {
                    frame.Close()?;
                    return Ok(false);
                }
                if self.ring.as_ref().map(|r| r.size) != Some(area.size) {
                    let tex_desc = D3D11_TEXTURE2D_DESC {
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
                    };
                    let mut created = Vec::with_capacity(RING_SLOTS);
                    for _ in 0..RING_SLOTS {
                        let mut dst = None;
                        self.device
                            .CreateTexture2D(&tex_desc, None, Some(&mut dst))?;
                        created.push(dst.unwrap());
                    }
                    let slots: [ID3D11Texture2D; RING_SLOTS] = created.try_into().unwrap();
                    self.ring = Some(StagingRing {
                        size: area.size,
                        slots,
                        next_write: 0,
                        pending: None,
                    });
                }
                let ring = self.ring.as_mut().unwrap();
                let mut write_idx = ring.next_write;
                if ring.pending == Some(write_idx) {
                    write_idx = (write_idx + 1) % RING_SLOTS;
                }
                let rect = D3D11_BOX {
                    left,
                    top,
                    front: 0,
                    right: left + width,
                    bottom: top + height,
                    back: 1,
                };
                let t0 = Instant::now();
                self.context.CopySubresourceRegion(
                    &ring.slots[write_idx],
                    0,
                    0,
                    0,
                    0,
                    &src,
                    0,
                    Some(&rect),
                );
                self.context.Flush();
                self.last_timing.copy_us = t0.elapsed().as_micros() as u64;
                ring.next_write = (write_idx + 1) % RING_SLOTS;
                newly_copied = Some(write_idx);
            }
            frame.Close()?;
        }

        let Some(ring) = self.ring.as_mut() else {
            return Ok(false);
        };
        if ring.size != area.size {
            self.ring = None;
            return Ok(false);
        }
        let read_idx = match (ring.pending, newly_copied) {
            (Some(old), Some(new_slot)) => {
                ring.pending = Some(new_slot);
                old
            }
            (Some(old), None) => old,
            (None, Some(new_slot)) => new_slot,
            (None, None) => return Ok(false),
        };
        let dst = &ring.slots[read_idx];
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let t_map = Instant::now();
        // SAFETY: dst is a valid read-only staging texture of exact client size.
        let map_res = unsafe {
            self.context.Map(
                dst,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut mapped),
            )
        };
        match map_res {
            Ok(()) => {
                self.last_timing.map_us = t_map.elapsed().as_micros() as u64;
                if ring.pending == Some(read_idx) {
                    ring.pending = None;
                }
                let len = mapped.RowPitch as usize * (height - 1) as usize + width as usize * bpp;
                unsafe {
                    upload(
                        std::slice::from_raw_parts(mapped.pData.cast::<u8>(), len),
                        mapped.RowPitch,
                    );
                    self.context.Unmap(dst, 0);
                }
                Ok(true)
            }
            Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                self.last_timing.map_us = t_map.elapsed().as_micros() as u64;
                if ring.pending.is_none() {
                    ring.pending = Some(read_idx);
                }
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }
}
