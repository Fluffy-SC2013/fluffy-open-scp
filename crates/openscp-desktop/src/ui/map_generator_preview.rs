//! Ephemeral layer thumbnails. Drop GPU image handles with the owning pane.
use super::*;
use base64::Engine;
use std::sync::Arc;
type Thumbnails = ([Arc<RenderImage>; 2], f64);
#[derive(Default)]
struct State {
    ready: Option<Result<Thumbnails, String>>,
}
#[derive(IntoElement)]
pub(super) struct Preview {
    pub owner: WeakEntity<Studio>,
    pub layer: usize,
    pub revision: u64,
}
fn make_images(map: MapProject, layer: usize, data: Vec<u16>) -> Result<Thumbnails, String> {
    let preview = map
        .layer_preview(layer, &data)?
        .ok_or("mapEditor.invalidGenerator")?;
    let get = |key: &str| -> Result<Arc<RenderImage>, String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(preview[key].as_str().unwrap_or_default())
            .map_err(|e| e.to_string())?;
        let data = image::load_from_memory(&bytes)
            .map_err(|e| e.to_string())?
            .into_rgba8();
        Ok(Arc::new(RenderImage::new(vec![image::Frame::new(data)])))
    };
    Ok((
        [get("noisePng")?, get("resultPng")?],
        preview["landCoverage"].as_f64().unwrap_or_default(),
    ))
}
impl RenderOnce for Preview {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = *cx.global::<Palette>();
        let l = p.language;
        let layer = self.layer;
        let key = SharedString::from(format!("layer-preview-{layer}-{}", self.revision));
        let state = w.use_keyed_state(key, cx, |_, cx: &mut Context<State>| {
            let snapshot = self.owner.upgrade().and_then(|owner| {
                let ed = owner.read(cx).editor.as_ref()?;
                let Content::Height {
                    project: Some(map),
                    data,
                    ..
                } = &ed.doc.content
                else {
                    return None;
                };
                Some((map.field_worker(), data.clone()))
            });
            if let Some((map, data)) = snapshot {
                cx.spawn(async move |owner, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { make_images(map, layer, data) })
                        .await;
                    let _ = owner.update(cx, |state, cx| {
                        state.ready = Some(result);
                        cx.notify()
                    });
                })
                .detach();
                cx.on_release(|state, cx| {
                    if let Some(Ok((images, _))) = state.ready.take() {
                        cx.defer(move |cx| {
                            for image in images {
                                crate::ui::frame_retirement::retire(cx, image);
                            }
                        });
                    }
                })
                .detach();
            }
            State::default()
        });
        match state.read(cx).ready.as_ref() {
            None => hint(p, l.t("更新地图预览…", "Updating map preview…")),
            Some(Err(e)) => hint(p, format!("{} · {e}", l.t("预览失败", "Preview failed")))
                .text_color(rgb(p.danger)),
            Some(Ok((images, coverage))) => {
                let mut pictures = row().flex_none();
                for (i, title) in [
                    l.t("原始噪声", "Raw noise"),
                    l.t("资源分布（笔刷前）", "Before brushes"),
                ]
                .into_iter()
                .enumerate()
                {
                    pictures = pictures.child(
                        column()
                            .flex_1()
                            .gap_1()
                            .items_center()
                            .child(hint(p, title))
                            .child(img(images[i].clone()).size(px(110.)).max_w_full()),
                    );
                }
                column()
                    .gap_1()
                    .child(pictures)
                    .child(hint(
                        p,
                        format!(
                            "{} {coverage:.1}%",
                            l.t("当前层覆盖地图面积", "Map coverage")
                        ),
                    ))
                    .debug_selector(|| "map-generator-preview".into())
            }
        }
    }
}
