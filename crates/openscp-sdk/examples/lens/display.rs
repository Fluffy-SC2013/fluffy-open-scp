//! Read the display containing most of the client. Never change Windows HDR.
use windows::Win32::Graphics::Dxgi::{Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, *};
use windows::core::Interface;
use windows_sys::Win32::{Devices::Display::*, Foundation::HWND, Graphics::Gdi::*};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hdr {
    // Linear scRGB units. 1.0 corresponds to 80 cd/m².
    pub white: f32,
    pub peak: f32,
}
impl Hdr {
    fn from_levels(white: u32, nits: f32) -> Option<Self> {
        let white = white as f32 / 1000.;
        if !(1.0..=6.0).contains(&white) || !nits.is_finite() || nits <= 80. * white {
            return None;
        }
        Some(Self {
            white,
            peak: nits.min(1000.) / 80.,
        })
    }
}

fn white_level(name: &[u16; 32]) -> Option<u32> {
    // SAFETY: counts are acquired from the same API. A topology change
    // between the queries returns an error and is retried next refresh.
    unsafe {
        let (mut n, mut m) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m) != 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut n,
            paths.as_mut_ptr(),
            &mut m,
            modes.as_mut_ptr(),
            std::ptr::null_mut(),
        ) != 0
        {
            return None;
        }
        for p in &paths[..n as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of_val(&src) as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0
                || src.viewGdiDeviceName.split(|v| *v == 0).next() != name.split(|v| *v == 0).next()
            {
                continue;
            }
            let mut target = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: size_of_val(&target) as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut target.header) == 0 {
                return Some(target.SDRWhiteLevel);
            }
        }
    }
    None
}
pub fn active(hwnd: HWND) -> Option<Hdr> {
    // SAFETY: only query the monitor of the supplied window and attached outputs.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else {
                break;
            };
            for i in 0.. {
                let Ok(output) = adapter.EnumOutputs(i) else {
                    break;
                };
                let Ok(output) = output.cast::<IDXGIOutput6>() else {
                    continue;
                };
                let Ok(desc) = output.GetDesc1() else {
                    continue;
                };
                if desc.Monitor.0 == monitor
                    && desc.AttachedToDesktop.as_bool()
                    && desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020
                {
                    return Hdr::from_levels(white_level(&desc.DeviceName)?, desc.MaxLuminance);
                }
            }
        }
    }
    None
}
#[test]
fn energy_limits() {
    assert_eq!(
        Hdr::from_levels(2000, 600.),
        Some(Hdr {
            white: 2.,
            peak: 7.5
        })
    );
    assert_eq!(Hdr::from_levels(1000, 2000.).unwrap().peak, 12.5);
    assert_eq!(Hdr::from_levels(0, 500.), None);
    assert_eq!(Hdr::from_levels(2500, 150.), None);
    assert_eq!(Hdr::from_levels(1000, f32::NAN), None);
}
