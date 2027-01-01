//! A GPUI scene keeps atlas tile IDs, not references to RenderImage. On
//! Windows it may be presented again between updates. Deleting an atlas
//! slot from App::defer can therefore leave the current scene dangling.
use gpui::{App, Global, RenderImage, Window};
use std::sync::Arc;

#[derive(Default)]
struct Retired(Vec<Arc<RenderImage>>);
impl Global for Retired {}

pub(super) fn retire(cx: &mut App, image: Arc<RenderImage>) {
    let queue = &mut cx.default_global::<Retired>().0;
    let first = queue.is_empty();
    queue.push(image);
    if first {
        // The old scene can still be presented until the replacement draws.
        cx.refresh_windows();
    }
}

/// Called at the start of the Studio root's render, after the old images
/// have been detached. A callback registered *here* runs after this draw,
/// never before it. New retirements during this frame go in the next batch.
pub(super) fn begin_frame(w: &Window, cx: &mut App) {
    let Some(queue) = cx.try_global::<Retired>() else {
        return;
    };
    if queue.0.is_empty() {
        return;
    }
    let batch = std::mem::take(&mut cx.global_mut::<Retired>().0);
    w.on_next_frame(move |window, _| {
        for image in batch {
            let _ = window.drop_image(image);
        }
    });
}
