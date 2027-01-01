//! Shared motion preference and easing from the original design tokens.
use super::Page;
use gpui::{Animation, AnimationExt, AnyElement, Div, IntoElement, Styled};
use std::time::Duration;

/// DefaultLayout.vue .page-enter-active. Key only on route changes, so
/// loading a result or moving the mouse doesn't restart the transition.
/// The separate editor surface is composited outside GPUI.
pub(super) fn route(page: Page, section: usize, content: Div) -> AnyElement {
    if page == Page::Editor || !motion_enabled() {
        return content.into_any_element();
    }
    content
        .with_animation(
            ("route-enter", page as usize * 16 + section),
            Animation::new(Duration::from_millis(280)).with_easing(ease),
            |element, t| element.opacity(t).relative().top(gpui::px(7. * (1. - t))),
        )
        .into_any_element()
}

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

// The overlay never participates in flex measurement or captures a click.
// Key the transition by the parent control, so unrelated redraws keep its progress.
struct Tint {
    from: f32,
    target: f32,
    since: std::time::Instant,
    held: std::rc::Rc<std::cell::Cell<bool>>,
}
impl Tint {
    fn sample(&self, now: std::time::Instant) -> f32 {
        let duration = if self.target > 0.15 { 0.08 } else { 0.17 };
        let progress = now.saturating_duration_since(self.since).as_secs_f32() / duration;
        if progress >= 1. {
            return self.target;
        }
        self.from + (self.target - self.from) * ease(progress)
    }
}

pub(crate) fn pressable<T: gpui::ParentElement>(control: T) -> T {
    use gpui::{
        DispatchPhase, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
        canvas,
    };
    if !motion_enabled() {
        return control;
    }
    control.child(
        canvas(
            |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal).id,
            |bounds, hit, w, _| {
                let hovered = hit.is_hovered(w);
                w.with_global_id("pointer-transition".into(), |id, w| {
                    w.with_element_state(id, |prior: Option<Tint>, w| {
                        let now = std::time::Instant::now();
                        let mut tint = prior.unwrap_or_else(|| Tint {
                            from: 0.,
                            target: 0.,
                            since: now,
                            held: Default::default(),
                        });
                        if !hovered {
                            tint.held.set(false);
                        }
                        let target = if tint.held.get() {
                            0.24
                        } else if hovered {
                            0.095
                        } else {
                            0.
                        };
                        let value = tint.sample(now);
                        if target != tint.target {
                            tint.from = value;
                            tint.target = target;
                            tint.since = now;
                        }
                        if value != target {
                            w.request_animation_frame();
                        }
                        if value > 0. {
                            w.paint_quad(
                                gpui::fill(bounds, gpui::hsla(0.59, 0.85, 0.6, value))
                                    .corner_radii(crate::ui::control_radius()),
                            );
                        }
                        w.on_mouse_event(move |_: &MouseMoveEvent, phase, w, _| {
                            if phase == DispatchPhase::Capture && hit.is_hovered(w) != hovered {
                                w.refresh();
                            }
                        });
                        if hovered {
                            let held = tint.held.clone();
                            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, _| {
                                if phase == DispatchPhase::Capture
                                    && e.button == MouseButton::Left
                                    && hit.is_hovered(w)
                                {
                                    held.set(true);
                                    w.refresh();
                                }
                            });
                            let held = tint.held.clone();
                            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, _| {
                                if phase == DispatchPhase::Capture
                                    && e.button == MouseButton::Left
                                    && held.replace(false)
                                {
                                    w.refresh();
                                }
                            });
                        }
                        ((), tint)
                    })
                });
            },
        )
        .absolute()
        .inset_0(),
    )
}

#[cfg(test)]
mod tests {
    use super::{Duration, Tint};
    #[test]
    fn button_tint_eases_and_can_reverse_mid_press() {
        let start = std::time::Instant::now();
        let mut tint = Tint {
            from: 0.,
            target: 0.24,
            since: start,
            held: Default::default(),
        };
        let half = start + Duration::from_millis(40);
        assert_eq!(tint.sample(start), 0.);
        let mid = tint.sample(half);
        assert!(mid > 0.12 && mid < 0.24);
        tint.from = mid;
        tint.target = 0.;
        tint.since = half;
        assert_eq!(tint.sample(half), mid);
        assert_eq!(tint.sample(half + Duration::from_millis(180)), 0.);
    }
}
