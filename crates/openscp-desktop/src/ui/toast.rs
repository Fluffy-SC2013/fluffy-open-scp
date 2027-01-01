//! FToastHost.vue / useToast.ts and the app-wide, in-window confirmation view.
use super::*;

struct Confirm {
    focus: FocusHandle,
    message: String,
    detail: Option<String>,
    actions: Vec<PromptButton>,
    selected: usize,
}
impl EventEmitter<PromptResponse> for Confirm {}
impl Focusable for Confirm {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
#[derive(Default)]
struct Active(std::collections::HashSet<WindowId>);
impl Global for Active {}
pub(super) fn confirming(w: &Window, cx: &App) -> bool {
    cx.try_global::<Active>()
        .is_some_and(|a| a.0.contains(&w.window_handle().window_id()))
}
pub(super) fn confirm(
    _: PromptLevel,
    message: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    w: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let id = w.window_handle().window_id();
    cx.default_global::<Active>().0.insert(id);
    let view = cx.new(|cx| {
        cx.on_release(move |_, cx| {
            cx.default_global::<Active>().0.remove(&id);
            cx.refresh_windows();
        })
        .detach();
        Confirm {
            focus: cx.focus_handle(),
            message: message.to_owned(),
            detail: detail.map(str::to_owned),
            actions: actions.to_vec(),
            selected: 0,
        }
    });
    cx.refresh_windows();
    handle.with_view(view, w, cx)
}
// The GPUI prompt API supplies plain text. Studio sends one destination per
// line, optionally preceded by its localized label and two spaces.
fn prompt_path(line: &str) -> Option<(&str, &str)> {
    let is_path = |s: &str| {
        let path = std::path::Path::new(s);
        path.is_absolute()
            || [".", ".build", "build", "assets"]
                .into_iter()
                .any(|root| path.starts_with(root))
    };
    if is_path(line) {
        return Some(("", line));
    }
    line.split_once("  ").filter(|(_, value)| is_path(value))
}

fn confirm_detail(p: Palette, text: String) -> Div {
    if !text.lines().any(|line| prompt_path(line).is_some()) {
        return muted(p, text).flex_none();
    }
    let mut body = stack().flex_none().min_w_0().gap_1();
    for (i, line) in text.lines().enumerate() {
        body = body.child(if let Some((label, value)) = prompt_path(line) {
            row()
                .flex_none()
                .min_w_0()
                .when(!label.is_empty(), |d| {
                    d.child(muted(p, label.to_owned()).flex_none())
                })
                .child(path_text(p, ("confirm-path", i), value))
        } else {
            muted(p, line.to_owned()).flex_none()
        });
    }
    body
}

impl Render for Confirm {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // GPUI prepaints a prompt as its own layout root. There is no parent for
        // absolute insets to stretch against. Use the current logical viewport
        // on every render, including resize and monitor scale changes.
        let viewport = w.viewport_size();
        let p = *cx.global::<Palette>();
        let mut controls = row().justify_end().gap_2();
        for (i, action) in self.actions.iter().enumerate() {
            controls = controls.child(
                div()
                    .id(("confirm-option", i))
                    .debug_selector(move || format!("confirm-{i}").into())
                    .text_size(px(13.))
                    .px_3()
                    .py_1()
                    .rounded(px(4.))
                    .border_1()
                    .cursor_pointer()
                    .map(crate::ui::pressable)
                    .border_color(rgb(if self.selected == i { p.brand } else { p.line }))
                    .when(i > 0, |d| d.bg(rgb(p.primary)).text_color(rgb(0xffffff)))
                    .hover(move |d| d.opacity(0.8))
                    .child(action.label().clone())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptResponse(i)))),
            );
        }
        div()
            .debug_selector(|| "confirm-mask".into())
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .items_center()
            .justify_center()
            .occlude()
            .bg(rgba(0x00000070))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let count = s.actions.len().max(1);
                match e.keystroke.key.as_str() {
                    "escape" => cx.emit(PromptResponse(0)),
                    "enter" | "space" => cx.emit(PromptResponse(s.selected)),
                    "left" | "right" | "tab" => {
                        let back = e.keystroke.key == "left" || e.keystroke.modifiers.shift;
                        s.selected = (s.selected + if back { count - 1 } else { 1 }) % count;
                        cx.notify();
                    }
                    _ => {}
                }
                cx.stop_propagation();
                w.prevent_default()
            }))
            .child(
                stack()
                    .debug_selector(|| "confirm-panel".into())
                    .w(px(460.))
                    .max_w(relative(0.94))
                    .p_4()
                    .rounded(crate::ui::control_radius())
                    .gap_3()
                    .bg(rgb(p.surface))
                    .border_1()
                    .border_color(rgb(p.line))
                    .shadow_lg()
                    .text_color(rgb(p.ink))
                    .child(
                        stack()
                            .id("confirm-body")
                            .max_h((viewport.height - px(144.)).max(px(48.)))
                            .overflow_y_scroll()
                            .gap_3()
                            .child(heading(self.message.clone()).flex_none())
                            .when_some(self.detail.clone(), |d, text| {
                                d.child(confirm_detail(p, text))
                            }),
                    )
                    .child(controls.flex_none().flex_wrap()),
            )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Notice {
    Saved,
    Success(&'static str, &'static str),
    Error(String),
    Info(&'static str, &'static str),
    Warning(&'static str, &'static str),
}
#[derive(Default)]
pub(in crate::ui) struct Host {
    serial: usize,
    items: Vec<(usize, Notice)>,
    last_error: Option<String>,
    build_error: Option<String>,
    last_saved: bool,
}
impl Host {
    fn dismiss(&mut self, id: usize) {
        self.items.retain(|(key, _)| *key != id);
    }
    fn changed(&mut self, failed: &Option<String>, saved: bool) -> Option<Notice> {
        let error = failed != &self.last_error;
        let success = saved && !self.last_saved;
        self.last_error.clone_from(failed);
        self.last_saved = saved;
        if error && let Some(message) = failed {
            return Some(Notice::Error(message.clone()));
        }
        (success && failed.is_none()).then_some(Notice::Saved)
    }
}
impl Notice {
    // Use the same solid fills in both themes. The dark foreground stays
    // legible on the status color, including the close and copy controls.
    fn colors(&self) -> (u32, u32) {
        match self {
            Self::Saved | Self::Success(..) => (0x47d19b, 0x006745),
            Self::Info(..) => (0x66adff, 0x034eab),
            Self::Warning(..) => (0xffb444, 0x994206),
            Self::Error(..) => (0xff7051, 0x920f12),
        }
    }
}
impl Studio {
    pub(super) fn toast(&mut self, item: Notice, cx: &mut Context<Self>) {
        self.push_toast(item, false, cx);
    }
    pub(super) fn build_failure(&mut self, error: Option<String>) {
        self.toasts.build_error.clone_from(&error);
        self.failed = error;
    }
    pub(super) fn push_toast(&mut self, item: Notice, build: bool, cx: &mut Context<Self>) {
        self.shell.notices.toast(&item, build);
        self.toasts.serial += 1;
        let id = self.toasts.serial;
        self.toasts.items.push((id, item));
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(4000))
                .await;
            let _ = this.update(cx, |s, cx| {
                s.toasts.dismiss(id);
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn toast_layer(&mut self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if let Some(item) = self.toasts.changed(&self.failed, self.saved) {
            let build = self.toasts.build_error.is_some() && self.toasts.build_error == self.failed;
            self.push_toast(item, build, cx);
        }
        self.toasts.build_error = None;
        if self.toasts.items.is_empty() || self.shell.notices.open {
            if let Some(view) = &mut self.viewport {
                view.overlay(None, w.scale_factor());
            }
            return None;
        }
        let l = self.language;
        let ink = Palette::new(l, false).ink;
        let width = (w.viewport_size().width - px(36.)).min(px(380.));
        let mut host = stack()
            .absolute()
            .right(px(18.))
            .top(px(48.))
            .w(width)
            .gap(px(8.));
        for (id, item) in self.toasts.items.iter().rev().take(3) {
            let id = *id;
            let localized;
            let (fill, stripe) = item.colors();
            let (title, message) = match item {
                Notice::Success(zh, en) | Notice::Info(zh, en) | Notice::Warning(zh, en) => {
                    (None, l.t(zh, en))
                }
                Notice::Saved => (None, l.t("已保存", "Saved")),
                Notice::Error(reason) => {
                    localized = feedback::message(reason, l);
                    (
                        Some(l.t("操作失败", "Operation failed")),
                        localized.as_str(),
                    )
                }
            };
            let mut body = stack()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .when_some(title, |d, title| {
                    d.child(heading(title).text_color(rgb(ink)))
                })
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .when(title.is_none(), |d| d.font_weight(FontWeight::MEDIUM))
                        .child(message.to_string()),
                );
            if let Notice::Error(reason) = item {
                let raw = reason.clone();
                body = body.child(
                    div()
                        .id(("copy-toast", id))
                        .debug_selector(move || format!("copy-toast-{id}").into())
                        .underline()
                        .hover(|d| d.opacity(0.75))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .map(crate::ui::pressable)
                        .child(l.t("复制诊断信息", "Copy diagnostic details"))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(raw.clone()))
                        }),
                );
            }
            let close = div()
                .id(("dismiss-toast", id))
                .debug_selector(move || format!("dismiss-toast-{id}").into())
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.))
                .rounded(crate::ui::control_radius())
                .text_size(px(18.))
                .hover(|d| d.bg(rgba(0x00000018)))
                .cursor_pointer()
                .map(crate::ui::pressable)
                .child("×")
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.toasts.dismiss(id);
                    cx.notify()
                }));
            let card = div()
                .flex()
                .debug_selector(move || format!("toast-card-{id}").into())
                .items_center()
                .when(title.is_some(), |d| d.items_start())
                .gap(px(12.))
                .occlude()
                .pl(px(12.))
                .pr(px(8.))
                .py(px(11.))
                .text_color(rgb(ink))
                .bg(rgb(fill))
                .w_full()
                .rounded(crate::ui::control_radius())
                .shadow_lg()
                .border_l_4()
                .border_color(rgb(stripe))
                .child(body)
                .child(close);
            host = if motion::motion_enabled() {
                host.child(card.with_animation(
                    ("toast", id),
                    Animation::new(Duration::from_millis(260)).with_easing(motion::ease),
                    |d, t| {
                        d.opacity(t)
                            .relative()
                            .left(px(42. * (1. - t)))
                            .top(px(-6. * (1. - t)))
                    },
                ))
            } else {
                host.child(card)
            };
        }
        if self.shell.page == Page::Editor {
            let this = cx.weak_entity();
            host = host.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        let _ = this.update(cx, |s, _| {
                            if let Some(view) = &mut s.viewport {
                                view.overlay(Some(bounds), w.scale_factor());
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        Some(host)
    }
}

#[cfg(all(test, feature = "overview-tests"))]
mod tests {
    use super::{Duration, Studio, confirming};
    use gpui::{AppContext, PromptLevel, TestAppContext, px, size};

    #[test]
    fn studio_feedback_status_colors_keep_dark_stripes_and_legible_text() {
        use super::{Locale, Notice, Palette};

        fn luminance(rgb: u32) -> f32 {
            let linear = |shift: u32| {
                let v = ((rgb >> shift) & 255) as f32 / 255.;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        }
        assert_eq!(
            Notice::Saved.colors(),
            Notice::Success("已保存", "Saved").colors()
        );
        let mut fills = std::collections::HashSet::new();
        let ink = Palette::new(Locale(false), false).ink;
        for item in [
            Notice::Saved,
            Notice::Info("", ""),
            Notice::Warning("", ""),
            Notice::Error(String::new()),
        ] {
            let (fill, edge) = item.colors();
            assert!(fills.insert(fill));
            let contrast = |color| (luminance(fill) + 0.05) / (luminance(color) + 0.05);
            assert!(contrast(edge) >= 3.);
            assert!(contrast(ink) >= 4.5);
        }
    }

    #[test]
    fn studio_feedback_dismiss_expiry_and_in_window_confirmation() {
        let mut app = TestAppContext::single();
        let timer = app.executor();
        app.update(|cx| {
            gpui_component::init(cx);
            crate::ui::init(cx);
        });
        let mut owner = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let studio = cx.new(|cx| {
                let mut studio = Studio::new(w, cx);
                studio.smoke = true;
                studio
            });
            owner = Some(studio.clone());
            gpui_component::Root::new(studio, w, cx)
        });
        let owner = owner.unwrap();
        cx.simulate_resize(size(px(1120.), px(800.)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            owner.update(cx, |s, cx| {
                s.failed = Some("detail".into());
                cx.notify();
            })
        });
        cx.run_until_parked();
        let card = cx.debug_bounds("toast-card-1").expect("error notification");
        let copy = cx.debug_bounds("copy-toast-1").expect("copy diagnostics");
        assert!(card.contains(&copy.center()));
        cx.simulate_click(copy.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("detail")
            );
        });
        let close = cx.debug_bounds("dismiss-toast-1").expect("toast close");
        assert!(close.center().x > px(1000.) && close.center().y < px(140.));
        cx.simulate_click(close.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            owner.update(cx, |s, cx| {
                assert!(s.toasts.items.is_empty());
                assert_eq!(s.failed.as_deref(), Some("detail"));
                s.failed = None;
                s.saved = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(owner.read(cx).toasts.items.len(), 1));
        timer.advance_clock(Duration::from_millis(4050));
        cx.run_until_parked();
        cx.update(|_, cx| assert!(owner.read(cx).toasts.items.is_empty()));
        for (action, choice) in [("escape", 0), ("tab enter", 1)] {
            let detail = "detail\n".repeat(if choice == 0 { 1 } else { 150 });
            let mut res = cx.update(|w, cx| {
                w.prompt(
                    PromptLevel::Warning,
                    "confirm",
                    Some(&detail),
                    &["cancel", "ok"],
                    cx,
                )
            });
            cx.run_until_parked();
            cx.update(|w, cx| assert!(confirming(w, cx)));
            assert!(cx.debug_bounds("confirm-0").is_some());
            for (width, height) in [(1120., 800.), (960., 600.), (1680., 920.)] {
                cx.simulate_resize(size(px(width), px(height)));
                cx.run_until_parked();
                let mask = cx.debug_bounds("confirm-mask").unwrap();
                assert_eq!(mask.size, size(px(width), px(height)));
                assert_eq!(mask.origin, gpui::Point::default());
                let panel = cx.debug_bounds("confirm-panel").unwrap();
                eprintln!("confirm {width} x {height}: {panel:?}");
                assert!(
                    (panel.center().x - px(width / 2.)).abs() <= px(1.),
                    "{panel:?}"
                );
                assert!(
                    (panel.center().y - px(height / 2.)).abs() <= px(1.),
                    "{panel:?}"
                );
                assert!(panel.size.width > px(300.) && panel.size.height > px(40.));
                assert!(panel.top() > px(0.) && panel.bottom() < px(height));
                let action = cx.debug_bounds("confirm-1").unwrap();
                assert!(action.bottom() < panel.bottom() && action.top() > panel.top());
            }
            cx.simulate_keystrokes(action);
            cx.run_until_parked();
            assert_eq!(res.try_recv().unwrap(), Some(choice));
            cx.update(|w, cx| assert!(!confirming(w, cx)));
        }
    }
}
