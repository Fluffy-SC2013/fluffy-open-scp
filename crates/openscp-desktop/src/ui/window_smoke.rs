//! Real GPUI hit-testing with an isolated store. No desktop/global input.
use super::window_controls::hwnd;
use super::*;
use std::time::Instant;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE, ShowWindowAsync};

pub(super) fn click(w: &mut Window, _: &mut App, x: f32, y: f32) {
    let x = if x < 0. {
        f32::from(w.viewport_size().width) + x
    } else {
        x
    };
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE},
    };
    let [x, y] = [x, y].map(|v| (v * w.scale_factor()).round() as isize);
    let pos = LPARAM((y << 16) | x);
    // Post to this isolated window only. This also checks GPUI's physical
    // to logical coordinate conversion at the current display scale.
    for (message, keys) in [(WM_MOUSEMOVE, 0), (WM_LBUTTONDOWN, 1), (WM_LBUTTONUP, 0)] {
        unsafe { PostMessageW(Some(hwnd(w)), message, WPARAM(keys), pos) }.unwrap();
    }
}
pub(super) fn drag_in_viewport(w: &Window, start: glam::Vec2, end: glam::Vec2) {
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE},
    };
    for (message, keys, pos) in [
        (WM_MOUSEMOVE, 0, start),
        (WM_LBUTTONDOWN, 1, start),
        (WM_MOUSEMOVE, 1, start.lerp(end, 0.5)),
        (WM_MOUSEMOVE, 1, end),
        (WM_LBUTTONUP, 0, end),
    ] {
        let [x, y] = pos
            .to_array()
            .map(|v| (v * w.scale_factor()).round() as isize);
        unsafe { PostMessageW(Some(hwnd(w)), message, WPARAM(keys), LPARAM((y << 16) | x)) }
            .unwrap();
    }
}

impl Studio {
    pub(super) fn check_window(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(w, async move |this, cx| {
            macro_rules! wait {
                ($ms:expr) => {
                    cx.background_executor()
                        .timer(Duration::from_millis($ms))
                        .await
                };
            }
            macro_rules! press {
                ($x:expr,$y:expr) => {
                    cx.update(|w, cx| click(w, cx, $x, $y)).unwrap()
                };
            }
            wait!(500);
            let start_max = cx
                .update(|w, _| {
                    eprintln!(
                        "Window viewport {:?} scale {} maximized {}",
                        w.viewport_size(),
                        w.scale_factor(),
                        w.is_maximized()
                    );
                    w.is_maximized()
                })
                .unwrap();
            press!(-69., 18.);
            wait!(360);
            cx.update(|w, _| assert_ne!(start_max, w.is_maximized(), "zoom"))
                .unwrap();
            press!(-69., 18.);
            wait!(360);
            cx.update(|w, _| assert_eq!(start_max, w.is_maximized(), "restore"))
                .unwrap();
            eprintln!("Window zoom and restore OK");
            press!(-198., 18.);
            wait!(400);
            cx.update(|w, _| assert!(w.is_fullscreen(), "enter fullscreen"))
                .unwrap();
            press!(-198., 18.);
            wait!(400);
            cx.update(|w, _| assert!(!w.is_fullscreen(), "exit fullscreen"))
                .unwrap();
            eprintln!("Window fullscreen OK");
            press!(-115., 18.);
            wait!(400);
            cx.update(|w, _| unsafe {
                assert!(IsIconic(hwnd(w)).as_bool(), "minimize");
                let _ = ShowWindowAsync(hwnd(w), SW_RESTORE);
            })
            .unwrap();
            wait!(420);
            cx.update(|w, _| unsafe { assert!(!IsIconic(hwnd(w)).as_bool()) })
                .unwrap();
            eprintln!("Window minimize OK");
            for compact in [true, false] {
                press!(30., 18.);
                wait!(105);
                this.update(cx, |s, _| assert_eq!(s.shell.compact, compact, "collapse"))
                    .unwrap();
            }
            this.update(cx, |s, cx| {
                assert!(!s.shell.working);
                // Explicit mutation must finish before the next page read.
                s.service(
                    cx,
                    |_| {
                        std::thread::sleep(Duration::from_millis(500));
                        Ok(())
                    },
                    |_, _, _| {},
                );
            })
            .unwrap();
            for (y, page) in [
                (157., Page::Docs),
                (191., Page::Notes),
                (266., Page::Packages),
                (80., Page::Overview),
            ] {
                let started = Instant::now();
                press!(78., y);
                for _ in 0..80 {
                    wait!(2);
                    if this.update(cx, |s, _| s.shell.page == page).unwrap() {
                        break;
                    }
                }
                let elapsed = started.elapsed();
                this.update(cx, |s, _| assert_eq!(s.shell.page, page, "nav y={y}"))
                    .unwrap();
                eprintln!("Window nav dispatch {page:?} {elapsed:?}");
                wait!(65);
            }
            wait!(700);
            this.update(cx, |s, _| {
                assert_eq!(s.shell.page, Page::Overview);
                assert!(!s.shell.pending_refresh);
                assert!(s.graphics_task.is_none());
            })
            .unwrap();
            press!(-164., 18.);
            wait!(160);
            this.update(cx, |s, _| assert_eq!(s.shell.page, Page::Settings))
                .unwrap();
            let lang = this.update(cx, |s, _| s.language.0).unwrap();
            for next in [!lang, lang] {
                press!(-308., 18.);
                wait!(120);
                this.update(cx, |s, _| assert_eq!(s.language.0, next, "language"))
                    .unwrap();
            }
            eprintln!("Window sidebar, menu during write, settings and language OK");
            macro_rules! key {
                ($key:expr) => {
                    cx.update(|w, cx| {
                        w.dispatch_keystroke(Keystroke::parse($key).unwrap(), cx);
                    })
                    .unwrap()
                };
            }
            press!(-232., 18.);
            wait!(160);
            this.update(cx, |s, _| {
                assert!(s.shell.notices.open);
                assert_eq!(s.shell.page, Page::Settings)
            })
            .unwrap();
            key!("escape");
            wait!(120);
            this.update(cx, |s, _| assert!(!s.shell.notices.open))
                .unwrap();
            key!("ctrl-k");
            wait!(200);
            this.update(cx, |s, _| {
                assert!(s.shell.navigation.searching);
                assert_eq!(s.shell.page, Page::Settings)
            })
            .unwrap();
            this.update_in(cx, |s, w, cx| s.verify_palette(w, cx))
                .unwrap();
            let review = std::env::var("OPENSCP_REVIEW_SEARCH_MS")
                .ok()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            eprintln!("Palette labels and clipping OK");
            wait!(review);
            key!("down");
            key!("enter");
            wait!(280);
            this.update(cx, |s, _| {
                assert_eq!(s.shell.page, Page::Docs);
                assert!(!s.shell.navigation.searching)
            })
            .unwrap();
            key!("ctrl-k");
            wait!(150);
            key!("escape");
            wait!(150);
            this.update(cx, |s, _| {
                assert_eq!(s.shell.page, Page::Docs);
                assert!(!s.shell.navigation.searching)
            })
            .unwrap();
            press!(-308., 18.);
            wait!(180);
            key!("ctrl-k");
            wait!(240);
            this.update_in(cx, |s, w, cx| s.verify_palette(w, cx))
                .unwrap();
            eprintln!("Palette second locale OK");
            wait!(review);
            this.update_in(cx, |s, w, cx| {
                s.shell
                    .navigation
                    .query
                    .update(cx, |v, cx| v.set_value("unknown-missing-123", w, cx))
            })
            .unwrap();
            wait!(180);
            key!("enter");
            wait!(180);
            this.update_in(cx, |s, w, cx| {
                assert!(s.shell.navigation.searching);
                s.shell
                    .navigation
                    .query
                    .update(cx, |v, cx| v.set_value("/packages", w, cx));
            })
            .unwrap();
            wait!(180);
            let (x, y) = cx
                .update(|w, _| {
                    let sz = w.viewport_size();
                    (
                        f32::from(sz.width) / 2.,
                        (f32::from(sz.height) * 0.14).min(120.) + 78.,
                    )
                })
                .unwrap();
            press!(x, y);
            wait!(400);
            this.update(cx, |s, _| {
                assert_eq!(s.shell.page, Page::Packages);
                assert!(!s.shell.navigation.searching);
            })
            .unwrap();
            press!(-308., 18.);
            wait!(200);
            eprintln!("Window notification and command palette OK");
            let pause = std::env::var("OPENSCP_REVIEW_PAGE_MS")
                .ok()
                .and_then(|m| m.parse::<u64>().ok())
                .unwrap_or(0);
            if pause > 0 {
                // Verify the real sidebar hit targets, including section gaps,
                // rather than calling the routing function directly.
                let height = cx
                    .update(|w, _| f32::from(w.viewport_size().height))
                    .unwrap();
                for (y, page) in [
                    (80., Page::Overview),
                    (114., Page::Settings),
                    (191., Page::Packages),
                    (225., Page::Maps),
                    (300., Page::Projects),
                    (334., Page::Runtime),
                    (409., Page::Docs),
                    (443., Page::Notes),
                    (477., Page::Knowledge),
                    (511., Page::Rendering),
                    (545., Page::Engine),
                    (620., Page::Feedback),
                ] {
                    if y < height {
                        press!(78., y);
                        eprintln!("Window sidebar click {page:?} at {y}");
                    } else {
                        eprintln!("Window sidebar offscreen {page:?}");
                        this.update_in(cx, |s, w, cx| s.go(page, w, cx)).unwrap();
                    }
                    wait!(300);
                    this.update(cx, |s, _| assert_eq!(s.shell.page, page))
                        .unwrap();
                    eprintln!("Window page {page:?}");
                    wait!(pause);
                }
            }
            this.update_in(cx, |s, w, cx| s.go(Page::Overview, w, cx))
                .unwrap();
            wait!(250);
            cx.update(|w, _| {
                if !w.is_maximized() {
                    w.resize(size(px(960.), px(600.)));
                }
            })
            .unwrap();
            wait!(350);
            cx.update(|w, _| eprintln!("Window close at {:?}", w.viewport_size()))
                .unwrap();
            this.update(cx, |s, cx| {
                assert!(!s.shell.working);
                s.service(
                    cx,
                    |_| {
                        std::thread::sleep(Duration::from_millis(400));
                        Ok(())
                    },
                    |_, _, _| {},
                );
                s.shell.reading = true;
            })
            .unwrap();
            eprintln!("Window closing during read");
            press!(-23., 18.);
            wait!(1100);
            assert!(cx.update(|_, _| ()).is_err(), "X failed to close");
        })
        .detach()
    }
}
