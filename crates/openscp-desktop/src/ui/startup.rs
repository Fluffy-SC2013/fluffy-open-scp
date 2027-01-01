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
    // Preview cards, split panes and the full workspace share the same loader.
    // Resolve the children's layout against this card in the same frame: the
    // window can be large while a road thumbnail is only 120 px tall.
    div()
        .size_full()
        .min_w_0()
        .min_h_0()
        .debug_selector(move || id.into())
        .overflow_hidden()
        .rounded(px(4.))
        .bg(rgb(p.bg))
        .child(
            canvas(
                move |bounds, window, cx| {
                    let mut content = loading_content(id, p, label, bounds.size).into_any_element();
                    content.prepaint_as_root(
                        bounds.origin,
                        size(
                            AvailableSpace::Definite(bounds.size.width),
                            AvailableSpace::Definite(bounds.size.height),
                        ),
                        window,
                        cx,
                    );
                    content
                },
                |_, mut content, window, cx| content.paint(window, cx),
            )
            .size_full(),
        )
}

fn loading_content(id: &'static str, p: Palette, label: SharedString, bounds: Size<Pixels>) -> Div {
    let width = f32::from(bounds.width).max(0.);
    let height = f32::from(bounds.height).max(0.);
    let show_name = width >= 84. && height >= 76.;
    let show_label = !label.is_empty() && width >= 105. && height >= 96.;
    let show_logo = width >= 34. && height >= 40.;
    let scale = ((width - 12.) / 144.)
        .min(height / if show_label { 183. } else { 142. })
        .clamp(0., 1.);
    let gap = (16. * scale).min((height - 72.).max(6.) / 3.);
    let name = (18. * scale).max(12.);
    let caption = (13. * scale).max(10.);
    let side = (64. * scale).max(18.).min((width - 8.).max(0.));
    let thickness = height.min(3.);
    let track = (144. * scale).max(36.).min((width * 0.92).max(0.));
    let bar = div().h_full().rounded(gpui::px(2.)).bg(rgb(p.primary));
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
        .w(bounds.width)
        .h(bounds.height)
        .items_center()
        .justify_center()
        .text_color(rgb(p.ink))
        .gap(px(gap))
        .when(show_logo, |d| {
            d.child(
                img(logo())
                    .debug_selector(move || format!("{id}-logo"))
                    .size(px(side))
                    .flex_none(),
            )
        })
        .when(show_name, |d| {
            d.child(
                div()
                    .debug_selector(move || format!("{id}-name"))
                    .text_size(px(name))
                    .line_height(px((name + 5.).round()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child("OpenSCP"),
            )
        })
        .child(
            div()
                .debug_selector(move || format!("{id}-progress"))
                .flex_none()
                .w(px(track))
                .h(px(thickness))
                .rounded(gpui::px(2.))
                .overflow_hidden()
                .bg(rgb(p.line))
                .child(bar),
        )
        .when(show_label, |d| {
            d.child(
                div()
                    .debug_selector(move || format!("{id}-caption"))
                    .max_w(px((width - 12.).max(0.)))
                    .text_size(px(caption))
                    .line_height(px((caption + 5.).round()))
                    .text_color(rgb(p.muted))
                    .truncate()
                    .child(label),
            )
        })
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
    fn studio_loading_fits_each_nested_thumbnail_and_survives_resize() {
        struct Card(f32, f32, bool);
        impl Render for Card {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let p = Palette::new(Locale(self.2), true);
                gpui::div().pl(px(63.)).pt(px(29.)).child(
                    gpui::div()
                        .w(px(self.0))
                        .h(px(self.1))
                        .child(startup_loading(
                            "thumb",
                            p,
                            p.language.t("正在加载预览…", "Loading preview…"),
                        )),
                )
            }
        }
        for (width, height) in [
            (216., 120.),
            (184., 118.),
            (164., 96.),
            (88., 76.),
            (66., 40.),
            (42., 13.),
            (14., 2.),
            (510., 320.),
        ] {
            // gpui 0.2.2's Frame::clear retains old debug_bounds for
            // children no longer in the tree. Isolate sizes, then resize
            // the card within the same window and switch languages.
            let mut test = TestAppContext::single();
            let (view, cx) = test.add_window_view(|_, _| Card(20., 4., false));
            cx.simulate_resize(size(px(1280.), px(800.)));
            cx.run_until_parked();
            for en in [false, true] {
                cx.update(|_, cx| {
                    view.update(cx, |s, cx| {
                        *s = Card(width, height, en);
                        cx.notify()
                    })
                });
                cx.run_until_parked();
                let b = cx.debug_bounds("thumb").unwrap();
                assert_eq!(b.size, size(px(width), px(height)));
                let mut previous = b.top();
                for part in [
                    "thumb-logo",
                    "thumb-name",
                    "thumb-progress",
                    "thumb-caption",
                ] {
                    let rect = cx.debug_bounds(part);
                    let visible = match part {
                        "thumb-caption" => width >= 105. && height >= 96.,
                        "thumb-logo" => width >= 34. && height >= 40.,
                        "thumb-name" => width >= 84. && height >= 76.,
                        _ => true,
                    };
                    assert_eq!(rect.is_some(), visible, "{part} {b:?}");
                    if let Some(r) = rect {
                        assert!(
                            r.top() >= previous && r.bottom() <= b.bottom(),
                            "{part} {r:?} in {b:?}"
                        );
                        assert!(
                            r.left() >= b.left() && r.right() <= b.right(),
                            "{part} {r:?} in {b:?}"
                        );
                        assert!(
                            (r.center().x - b.center().x).abs() <= px(1.),
                            "{part} {r:?} in {b:?}"
                        );
                        previous = r.bottom();
                    }
                }
            }
        }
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
