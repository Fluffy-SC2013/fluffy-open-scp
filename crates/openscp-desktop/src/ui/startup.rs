//! Cold start follows index.html #app-startup, while page loaders follow
//! FStartupLoading.vue. Neither one owns or gates any background task.
use super::*;
use gpui::{Animation, AnimationExt};
use std::{sync::OnceLock, time::Instant};

pub(super) fn logo() -> Arc<gpui::Image> {
    static ICON: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    ICON.get_or_init(|| {
        Arc::new(gpui::Image::from_bytes(
            gpui::ImageFormat::Png,
            include_bytes!("../../../../public/scp-logo.png").to_vec(),
        ))
    })
    .clone()
}

const BRAND: &str = "OPENSCP";
const RISE_MS: f32 = 460.;
const STEP_MS: f32 = 72.;
const LEAD_MS: f32 = 50.;
const FADE_MS: f32 = 200.;
const SETTLED_MS: f32 = RISE_MS + STEP_MS * (BRAND.len() - 1) as f32 - LEAD_MS;

#[derive(Default)]
pub(super) enum Wordmark {
    #[default]
    Initial,
    Playing(Instant),
    Finished,
}

impl Wordmark {
    pub(super) fn frame(&mut self, w: &mut Window, skip: bool) -> Option<Mark> {
        if matches!(self, Self::Finished) {
            return None;
        }
        let frame = self.at(Instant::now(), !skip && motion::motion_enabled())?;
        w.request_animation_frame();
        Some(frame)
    }

    pub(super) fn dismiss(&mut self) -> bool {
        if matches!(self, Self::Finished) {
            return false;
        }
        *self = Self::Finished;
        true
    }

    fn at(&mut self, now: Instant, animate: bool) -> Option<Mark> {
        let ms = match *self {
            Self::Initial => {
                *self = Self::Playing(now);
                0.
            }
            Self::Playing(start) => now.duration_since(start).as_secs_f32() * 1000.,
            Self::Finished => return None,
        };
        if !animate || ms >= SETTLED_MS + FADE_MS {
            *self = Self::Finished;
            return None;
        }
        Some(Mark(ms))
    }
}

pub(super) struct Mark(f32);

impl Mark {
    fn fading(&self) -> bool {
        self.0 >= SETTLED_MS
    }

    fn letter(&self, index: usize) -> f32 {
        let t = (self.0 + LEAD_MS - STEP_MS * index as f32) / RISE_MS;
        motion::bezier(t, 0.22, 0.68, 0.34, 1.)
    }

    fn opacity(&self) -> f32 {
        if !self.fading() {
            return 1.;
        }
        1. - motion::bezier((self.0 - SETTLED_MS) / FADE_MS, 0., 0., 0.58, 1.)
    }

    pub(super) fn view(&self, width: Pixels) -> Div {
        let em = (f32::from(width) * 0.084).clamp(48., 180.);
        div()
            .size_full()
            .debug_selector(|| "openscp-wordmark".into())
            .flex()
            .items_center()
            .justify_center()
            .gap(px(em * 0.025))
            .font_family("Segoe UI")
            .text_size(px(em))
            .font_weight(FontWeight::BOLD)
            .line_height(px(em))
            .text_color(rgb(0xf4f6fb))
            .bg(rgb(0x0c152a))
            .opacity(self.opacity())
            .children(BRAND.chars().enumerate().map(|(i, ch)| {
                let visible = self.letter(i);
                div()
                    .debug_selector(move || format!("openscp-letter-{i}"))
                    .relative()
                    .top(px(em * 0.24 * (1. - visible)))
                    .opacity(visible)
                    .child(ch.to_string())
            }))
    }
}

// CSS translates by a percentage of the indicator, not the whole track.
fn progress_offset(t: f32) -> f32 {
    0.4 * (4.5 * motion::bezier(t, 0.42, 0., 0.58, 1.) - 1.)
}

pub(super) fn startup_loading(
    id: &'static str,
    p: Palette,
    label: impl Into<SharedString>,
) -> impl IntoElement {
    let label = label.into();
    let bar = div().h_full().rounded_full().bg(rgb(p.primary));
    let bar = if motion::motion_enabled() {
        bar.w(relative(0.4))
            .relative()
            .with_animation(
                id,
                Animation::new(Duration::from_millis(1300)).repeat(),
                |d, t| d.left(relative(progress_offset(t))),
            )
            .into_any_element()
    } else {
        bar.w_full().into_any_element()
    };
    stack()
        .size_full()
        .overflow_hidden()
        .debug_selector(move || id.into())
        .items_center()
        .justify_center()
        .bg(rgb(p.bg))
        .text_color(rgb(p.ink))
        .rounded(px(4.))
        .gap(px(16.))
        .child(
            img(logo())
                .debug_selector(move || format!("{id}-logo"))
                .size(px(64.))
                .flex_none(),
        )
        .child(
            div()
                .text_size(px(18.))
                .line_height(px(23.))
                .font_weight(FontWeight::SEMIBOLD)
                .child("OpenSCP"),
        )
        .child(
            div()
                .debug_selector(move || format!("{id}-progress"))
                .flex_none()
                .w(px(144.))
                .max_w_full()
                .h(px(3.))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(p.line))
                .child(bar),
        )
        .when(!label.is_empty(), |d| d.child(muted(p, label)))
}

#[cfg(test)]
mod tests {
    use super::{Arc, Duration, Instant, Wordmark, logo, progress_offset};
    #[cfg(feature = "overview-tests")]
    use super::{Locale, Mark, Palette, startup_loading};
    #[cfg(feature = "overview-tests")]
    use gpui::{Context, TestAppContext, Window, prelude::*, px, size};

    #[test]
    fn startup_wordmark_staggers_and_only_runs_once() {
        let start = Instant::now();
        let time = |ms| start + Duration::from_millis(ms);
        let mut wordmark = Wordmark::default();
        let initial = wordmark.at(start, true).unwrap();
        assert!(initial.letter(0) > 0.);
        assert_eq!(initial.letter(1), 0.);
        let rising = wordmark.at(time(411), true).unwrap();
        assert_eq!(rising.letter(0), 1.);
        assert!(rising.letter(6) > 0. && !rising.fading());
        let fading = wordmark.at(time(942), true).unwrap();
        assert!(fading.fading() && (0. ..1.).contains(&fading.opacity()));
        assert_eq!(fading.letter(6), 1.);
        assert!(wordmark.at(time(1043), true).is_none());
        assert!(wordmark.at(time(1044), true).is_none());
        assert!(Wordmark::default().at(start, false).is_none());
        let mut dismissed = Wordmark::default();
        assert!(dismissed.at(start, true).is_some());
        assert!(dismissed.dismiss());
        assert!(dismissed.at(time(1), true).is_none());
        assert!(!dismissed.dismiss());
    }

    #[test]
    fn startup_loading_track_enters_and_exits_fully() {
        assert_eq!(progress_offset(0.), -0.4);
        assert!((progress_offset(0.5) - 0.5).abs() < 0.001);
        assert!(progress_offset(1.) > 1.);
        assert!(Arc::ptr_eq(&logo(), &logo()));
    }

    #[cfg(feature = "overview-tests")]
    #[test]
    fn startup_wordmark_and_page_loader_fit_their_surfaces() {
        struct Surface(Option<Mark>);
        impl Render for Surface {
            fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                match &self.0 {
                    Some(mark) => mark.view(w.viewport_size().width).into_any_element(),
                    None => {
                        let p = Palette::new(Locale(false), true);
                        startup_loading("fixture", p, p.language.t("加载中", "Loading"))
                            .into_any_element()
                    }
                }
            }
        }
        let mut test = TestAppContext::single();
        let (view, cx) = test.add_window_view(|_, _| Surface(Some(Mark(400.))));
        cx.simulate_resize(size(px(1280.), px(800.)));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let first = cx.debug_bounds("openscp-letter-0").unwrap();
        let last = cx.debug_bounds("openscp-letter-6").unwrap();
        assert!(first.origin.y < last.origin.y);
        assert!((first.left() + last.right() - px(1280.)).abs() <= px(2.));
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.0 = None;
                cx.notify()
            })
        });
        cx.simulate_resize(size(px(320.), px(400.)));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        let icon = cx.debug_bounds("fixture-logo").unwrap();
        let bar = cx.debug_bounds("fixture-progress").unwrap();
        assert_eq!(icon.size, size(px(64.), px(64.)));
        assert_eq!(bar.size, size(px(144.), px(3.)));
        assert_eq!(icon.center().x, px(160.));
        assert_eq!(bar.center().x, icon.center().x);
        assert!(bar.top() > icon.bottom());
    }
}
