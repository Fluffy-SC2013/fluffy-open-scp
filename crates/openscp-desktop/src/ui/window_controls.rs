//! Windows uses a client title bar. Only the unused middle of Navbar is a
//! caption hit target. Native controls must remain clickable in fullscreen.
use super::*;
use gpui_component::tooltip::Tooltip;

#[cfg(windows)]
pub(super) fn hwnd(w: &Window) -> windows::Win32::Foundation::HWND {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(w).unwrap().as_raw() else {
        unreachable!()
    };
    windows::Win32::Foundation::HWND(handle.hwnd.get() as _)
}

impl Studio {
    pub(in crate::ui) fn release_for_close(&mut self, window: &Window, cx: &mut Context<Self>) {
        // GPUI's remove_window only marks the window for removal. WindowsWindow
        // schedules DestroyWindow after dropping the root view. Hide the HWND
        // before destroying the swap chain or releasing large package caches.
        #[cfg(all(windows, not(test)))]
        {
            use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};
            // SAFETY: we own the live top-level window on its UI thread.
            unsafe { let _ = ShowWindow(hwnd(window), SW_HIDE); }
        }
        #[cfg(any(not(windows),test))]
        let _ = window;

        self.shell.read_generation = self.shell.read_generation.wrapping_add(1);
        self.shell.pending_refresh = false;
        self.shell.working = false;
        self.shell.reading = false;
        self.shell.read_only_job = false;
        self.cancel_map_load();
        // Native child windows must be destroyed on this thread. The package
        // index, runtime, and independent GPU resources can drop off-thread.
        self.viewport = None;
        self.graphics_task = None;
        let resources = (
            self.shell.services.take(),
            self.package.take(),
            self.prepared.take(),
            self.editor.take(),
            self.gpu.take(),
        );
        cx.background_executor().spawn(async move { drop(resources) }).detach();
    }
}

#[cfg(windows)]
fn toggle_zoom(w: &Window) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, ShowWindowAsync};
    if w.is_fullscreen() {
        w.toggle_fullscreen()
    } else if w.is_maximized() {
        // GPUI 0.2.2 zoom() always issues SW_MAXIMIZE on Windows.
        unsafe {
            let _ = ShowWindowAsync(hwnd(w), SW_RESTORE);
        }
    } else {
        w.zoom_window()
    }
}
#[cfg(not(windows))]
fn toggle_zoom(w: &Window) {
    if w.is_fullscreen() {
        w.toggle_fullscreen()
    } else {
        w.zoom_window()
    }
}

pub(super) fn controls(p: Palette, w: &Window, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let restore = w.is_maximized() || w.is_fullscreen();
    let mut buttons = row().gap_0().h_full().flex_none().ml(px(12.));
    for (id, icon, title) in [
        (
            "minimize",
            IconName::WindowMinimize,
            l.t("最小化", "Minimize"),
        ),
        (
            "maximize",
            if restore {
                IconName::WindowRestore
            } else {
                IconName::WindowMaximize
            },
            if restore {
                l.t("还原", "Restore")
            } else {
                l.t("最大化", "Maximize")
            },
        ),
        ("close", IconName::WindowClose, l.t("关闭", "Close")),
    ] {
        buttons = buttons.child(
            row()
                .id(id)
                .debug_selector(move || format!("window-{id}").into())
                .w(px(46.))
                .h_full()
                .flex_none()
                .justify_center()
                .text_color(rgb(p.muted))
                .hover(move |d| {
                    if id == "close" {
                        d.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff))
                    } else {
                        d.bg(rgb(p.hover)).text_color(rgb(p.ink))
                    }
                })
                .tooltip(move |w, cx| Tooltip::new(title).rounded(crate::ui::control_radius()).build(w, cx))
                .child(Icon::new(icon).size(px(12.)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    cx.stop_propagation();
                    match id {
                        "minimize" => w.minimize_window(),
                        "maximize" => toggle_zoom(w),
                        _ => {
                            if s.close(w, cx) {
                                w.remove_window()
                            }
                        }
                    }
                })),
        );
    }
    buttons
}

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[core::prelude::v1::test]
fn title_drag_preserves_native_mouse_down() {
    use gpui::{AppContext, TestAppContext};
    let mut app = TestAppContext::single();
    app.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let (_, cx) = app.add_window_view(|w, cx| {
        let view = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.startup.dismiss();
            s.shell.page = Page::Packages;
            s.shell.working = true;
            s
        });
        gpui_component::Root::new(view, w, cx)
    });
    for width in [1280., 960.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        cx.run_until_parked();
        let drag = cx.debug_bounds("title-drag").unwrap();
        assert!(drag.size.width > px(100.) && drag.size.height >= px(32.));
        // Exercise both the page title and the empty part of the caption.
        for position in [
            gpui::point(drag.left() + px(30.), drag.center().y),
            drag.center(),
        ] {
            cx.simulate_mouse_move(position, None, Default::default());
            for click_count in [1, 2] {
                cx.simulate_event(gpui::MouseDownEvent {
                    position,
                    button: MouseButton::Left,
                    click_count,
                    first_mouse: false,
                    modifiers: Default::default(),
                });
                assert!(
                    !cx.update(|w, _| w.default_prevented()),
                    "native caption action cancelled at {position:?}, clicks={click_count}"
                );
                cx.simulate_mouse_up(position, MouseButton::Left, Default::default());
            }
        }
    }
}
