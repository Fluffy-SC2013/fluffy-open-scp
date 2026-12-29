#![cfg_attr(all(not(debug_assertions), windows), windows_subsystem = "windows")]
mod document;
mod edit;
mod gpu;
#[cfg(test)]
mod tests;
mod ui;
mod viewport;

use gpui::{prelude::*, *};
use std::path::PathBuf;
fn main() {
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    #[cfg(debug_assertions)]
    let start = std::time::Instant::now();

    Application::new().run(move |cx: &mut App| {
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
                    ..Default::default()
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
                window.defer(cx, move |_, cx| {
                    #[cfg(debug_assertions)]
                    eprintln!("OpenSCP window created: {:?}", start.elapsed());
                    if let Some(path) = initial {
                        let _ = weak.update(cx, |s, cx| s.load(path, document::Open::Auto, cx));
                    }
                });
                view
            },
        )
        .expect("OpenSCP");
        cx.activate(true);
    });
}
