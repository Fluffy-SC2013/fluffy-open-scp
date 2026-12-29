#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod asset_surface;
mod assets;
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
    let start = std::time::Instant::now();
    let measure =
        cfg!(debug_assertions) || std::env::var("OPENSCP_DESKTOP_SMOKE").as_deref() == Ok("1");
    let isolated = cfg!(all(feature = "shell-smoke", debug_assertions))
        && initial.as_deref() == Some(std::path::Path::new("--isolated-smoke"));
    let opening = initial.filter(|_| !isolated).map(ui::Opening::begin);

    Application::new()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            ui::init(cx);
            // Preserve the original 1280 x 800 restore size, limited by the
            // display in logical pixels. Let Windows fit smaller work areas.
            let display = cx
                .primary_display()
                .map(|d| d.bounds().size)
                .unwrap_or(size(px(1366.), px(900.)));
            let initial_size = size(
                px(1280.).min(display.width * 0.95),
                px(800.).min(display.height * 0.9),
            );
            let bounds = Bounds::centered(None, initial_size, cx);
            let initial_bounds = if initial_size.width < px(1280.) || initial_size.height < px(800.)
            {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            };
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(initial_bounds),
                    window_min_size: Some(size(
                        px(960.).min(initial_size.width),
                        px(600.).min(initial_size.height),
                    )),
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
                        if measure {
                            eprintln!("OpenSCP window created: {:?}", start.elapsed());
                        }
                        #[cfg(all(feature = "shell-smoke", debug_assertions))]
                        if isolated {
                            let _ = weak.update(cx, |s, cx| s.smoke_shell(window, cx));
                            return;
                        }
                        let _ = window;
                        if let Some(path) = opening {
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
