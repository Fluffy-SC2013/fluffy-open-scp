//! Shared motion preference and easing from the original design tokens.
pub(super) fn motion_enabled() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| {
            let mut enabled = 1i32;
            // SAFETY: SPI_GETCLIENTAREAANIMATION writes a single BOOL.
            unsafe {
                SystemParametersInfoW(
                    SPI_GETCLIENTAREAANIMATION,
                    0,
                    Some(std::ptr::addr_of_mut!(enabled).cast()),
                    Default::default(),
                )
                .is_err()
                    || enabled != 0
            }
        })
    }
    #[cfg(any(not(windows), test))]
    {
        !cfg!(test)
    }
}

// --motion-ease-out = cubic-bezier(.22, 1, .36, 1).
pub(super) fn ease(progress: f32) -> f32 {
    bezier(progress, 0.22, 1., 0.36, 1.)
}

pub(super) fn bezier(progress: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if !(0.0..1.).contains(&progress) || progress == 0. {
        return progress.clamp(0., 1.);
    }
    let curve = |t: f32, p1: f32, p2: f32| {
        let u = 1. - t;
        t * (3. * u * u * p1 + 3. * u * t * p2 + t * t)
    };
    let (mut a, mut b) = (0., 1.);
    for _ in 0..12 {
        let t = (a + b) * 0.5;
        if curve(t, x1, x2) < progress {
            a = t
        } else {
            b = t
        }
    }
    curve((a + b) * 0.5, y1, y2)
}
