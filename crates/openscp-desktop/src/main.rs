#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod document;
mod edit;
mod gpu;
mod lot_preview;
mod scene_floor;
#[cfg(test)]
mod tests;
mod ui;
mod viewport;

use gpui::{prelude::*, *};
use std::path::PathBuf;
fn main() {
    // GPUI 0.2.2 creates a topmost DirectComposition visual. That covers
    // every child HWND, including our DX12 canvas. Use GPUI's native HWND
    // swap chain so Windows can composite the child above the editor.
    #[cfg(windows)]
    // SAFETY: first instruction in main, before GPUI starts any threads.
    unsafe {
        std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1");
    }
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    #[cfg(debug_assertions)]
    let start = std::time::Instant::now();

    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            ui::init(cx);
            let bounds = Bounds::centered(None, size(px(1240.), px(800.)), cx);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(920.), px(610.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("OpenSCP".into()),
                        ..gpui_component::TitleBar::title_bar_options()
                    }),
                    ..Default::default()
                },
                move |window, cx| {
                    let view = cx.new(|cx| ui::Studio::new(window, cx));
                    let weak = view.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        weak.update(cx, |s, cx| s.close(window, cx)).unwrap_or(true)
                    });
                    let weak = view.downgrade();
                    window.defer(cx, move |window, cx| {
                        #[cfg(debug_assertions)]
                        eprintln!("OpenSCP window created: {:?}", start.elapsed());
                        #[cfg(all(feature = "shell-smoke", debug_assertions))]
                        if initial.as_deref() == Some(std::path::Path::new("--isolated-smoke")) {
                            let _ = weak.update(cx, |s, cx| s.smoke_shell(window, cx));
                            return;
                        }
                        let _ = window;
                        if let Some(path) = initial {
                            let _ = weak.update(cx, |s, cx| s.open_initial(path, cx));
                        } else {
                            let _ = weak.update(cx, |s, cx| s.start(cx));
                        }
                    });
                    cx.new(|cx| gpui_component::Root::new(view, window, cx))
                },
            )
            .expect("OpenSCP");
            cx.activate(true);
        });
}
