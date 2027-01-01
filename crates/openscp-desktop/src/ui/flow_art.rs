use super::*;
use image::{DynamicImage, ImageFormat};
use sc_map::authored_artwork::{COVERS, CoverSpec};
use std::{cell::Cell, io::Cursor, rc::Rc};

fn title(slot: CoverSpec, l: Locale) -> &'static str {
    match slot.kind {
        "browseSellSheet" => l.t("存档封面", "Saved game cover"),
        "thumb" => l.t("地图选择封面", "Map selection cover"),
        _ => l.t("加载界面封面", "Loading screen cover"),
    }
}

fn dims((w, h): (u32, u32)) -> Vec2 {
    Vec2::new(w as f32, h as f32)
}

struct Crop {
    slot: CoverSpec,
    source: Arc<DynamicImage>,
    preview: Arc<gpui::Image>,
    view: View,
    drag: Option<Vec2>,
}

#[derive(Clone, Copy)]
struct View {
    size: Vec2,
    target: Vec2,
    zoom: f32,
    center: Vec2,
}

impl View {
    fn new(size: Vec2, target: Vec2) -> Self {
        Self {
            size,
            target,
            zoom: 1.,
            center: size * 0.5,
        }
    }

    fn span(self) -> Vec2 {
        (self.target * (self.size / self.target).min_element() / self.zoom)
            .round()
            .max(Vec2::ONE)
            .min(self.size)
    }

    // Round once for both the displayed frame and PNG export. Keep fractional
    // pointer movement between events, especially for a small source at 12x.
    fn region(self) -> (Vec2, Vec2) {
        let span = self.span();
        (
            (self.center - span * 0.5)
                .round()
                .clamp(Vec2::ZERO, self.size - span),
            span,
        )
    }

    fn change(&mut self, delta: Vec2, zoom: f32, anchor: Vec2) {
        let before = self.span();
        self.zoom = (self.zoom * zoom).clamp(1., 12.);
        let after = self.span();
        let offset = (anchor.clamp(Vec2::ZERO, Vec2::ONE) - Vec2::splat(0.5)) * (before - after);
        self.center =
            (self.center + offset - delta * after).clamp(after * 0.5, self.size - after * 0.5);
    }
}

impl Crop {
    fn new(image: DynamicImage, slot: CoverSpec, encoded: bool) -> Result<Self, CommandError> {
        // A previously saved PNG is already compensated for the launcher's
        // non-square scaling. Reopening and applying it must not crop twice.
        let target = dims(if encoded { slot.size } else { slot.display });
        let size = dims((image.width(), image.height()));
        Ok(Self {
            slot,
            preview: preview(&image)?,
            source: Arc::new(image),
            view: View::new(size, target),
            drag: None,
        })
    }
}

#[derive(Default)]
pub(super) struct Artwork {
    thumbs: Vec<Option<Arc<gpui::Image>>>,
    pending: Option<Crop>,
}
impl Artwork {
    pub(super) fn cropping(&self) -> bool {
        self.pending.is_some()
    }
}
fn image_bytes(im: &DynamicImage) -> Result<Vec<u8>, CommandError> {
    let mut data = Cursor::new(Vec::new());
    im.write_to(&mut data, ImageFormat::Png)
        .map_err(support::invalid)?;
    Ok(data.into_inner())
}
fn read_image(bytes: &[u8]) -> Result<DynamicImage, CommandError> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(support::invalid)?;
    let (w, h) = reader.into_dimensions().map_err(support::invalid)?;
    if w == 0 || h == 0 || w > 16384 || h > 16384 || u64::from(w) * u64::from(h) > 67108864 {
        return Err(support::invalid("image.size"));
    }
    image::load_from_memory(bytes).map_err(support::invalid)
}
fn preview(im: &DynamicImage) -> Result<Arc<gpui::Image>, CommandError> {
    let data = image_bytes(&im.thumbnail(1200, 900))?;
    Ok(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        data,
    )))
}
fn cropped(im: &DynamicImage, slot: CoverSpec, view: View) -> DynamicImage {
    let (o, d) = view.region();
    im.crop_imm(o.x as u32, o.y as u32, d.x as u32, d.y as u32)
        .resize_exact(
            slot.size.0,
            slot.size.1,
            image::imageops::FilterType::Lanczos3,
        )
}

// Launcher control 0x32a27fa1 clips its 322×145 bitmap to a 160×145
// viewport. The save tile (0xc1806b34) places both title rows over the image.
fn cover_preview(
    slot: CoverSpec,
    image: Arc<gpui::Image>,
    crop: Option<(View, Rc<Cell<Bounds<Pixels>>>)>,
) -> impl IntoElement {
    canvas(
        move |bounds, w, cx| {
            let full = dims(slot.display);
            let thumb = slot.kind == "thumb";
            let edit = crop.is_some();
            let clipped = thumb && !edit;
            let visible = if clipped {
                Vec2::new(160., full.y)
            } else {
                full
            };
            let area = Vec2::new(bounds.size.width.into(), bounds.size.height.into());
            let frame = (visible * (area / visible).min_element())
                .round()
                .max(Vec2::ONE);
            let offset = xy(bounds.origin) + (area - frame) * 0.5;
            let screen = Bounds::new(
                point(px(offset.x), px(offset.y)),
                size(px(frame.x), px(frame.y)),
            );
            let (origin, span) = if let Some((view, measured)) = crop {
                measured.set(screen);
                let (origin, span) = view.region();
                (origin / view.size, span / view.size)
            } else if clipped {
                (Vec2::new(80. / full.x, 0.), visible / full)
            } else {
                (Vec2::ZERO, Vec2::ONE)
            };
            let output = frame / span;
            let translation = -origin * output;
            let mut surface = div().relative().size_full().overflow_hidden().child(
                img(image)
                    .absolute()
                    .left(px(translation.x))
                    .top(px(translation.y))
                    .w(px(output.x))
                    .h(px(output.y))
                    .object_fit(ObjectFit::Fill),
            );
            if thumb && edit {
                for (start, end) in [(0., 80.), (240., full.x)] {
                    surface = surface.child(
                        div()
                            .absolute()
                            .top_0()
                            .h_full()
                            .left(relative(start / full.x))
                            .w(relative((end - start) / full.x))
                            .bg(rgba(0x030813b0)),
                    );
                }
            }
            if slot.kind == "loadingBackdrop" && edit {
                // Faint guides for the title and tips in the 1280×768
                // loading layout. Their actual positions scale with the window.
                for (top, height) in [(268., 126.), (604., 164.)] {
                    surface = surface.child(
                        div()
                            .absolute()
                            .left_0()
                            .w_full()
                            .top(relative(top / 768.))
                            .h(relative(height / 768.))
                            .bg(rgba(0xffffff4c)),
                    );
                }
            } else if slot.kind != "loadingBackdrop" {
                surface = surface.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(relative(if thumb { 20. / full.y } else { 42. / full.y }))
                        .bg(rgba(0x03081375)),
                );
            }
            if edit {
                surface = surface.child(
                    div()
                        .absolute()
                        .top_0()
                        .h_full()
                        .left(relative(if thumb { 80. / full.x } else { 0. }))
                        .w(relative(if thumb { 160. / full.x } else { 1. }))
                        .border_1()
                        .border_color(rgba(0xffffffdd)),
                );
            }
            let mut content = surface.into_any_element();
            content.prepaint_as_root(
                screen.origin,
                size(
                    AvailableSpace::Definite(screen.size.width),
                    AvailableSpace::Definite(screen.size.height),
                ),
                w,
                cx,
            );
            content
        },
        |_, mut content, w, cx| content.paint(w, cx),
    )
    .size_full()
}
impl Flow {
    pub(in crate::ui::shell) fn cropping_map(&self) -> bool {
        self.images.cropping()
    }
    fn image_config(&self) -> &serde_json::Value {
        self.cities
            .as_ref()
            .map(|layout| &layout.recipe)
            .unwrap_or(&serde_json::Value::Null)
    }
    fn edit_image_config(&mut self) -> Option<&mut serde_json::Value> {
        let layout = self.cities.as_mut()?;
        layout.modified = true;
        Some(&mut layout.recipe)
    }
}
impl Studio {
    pub(in crate::ui::shell) fn show_artwork(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if self.shell.flow.show_images {
            if !self.shell.flow.images.cropping() {
                self.shell.flow.show_images = false;
                cx.notify()
            }
            return;
        }
        let Some(project) = self.shell.flow.cities.as_ref().map(|v| v.project.clone()) else {
            return;
        };
        let cfg = self.shell.flow.image_config();
        let values = cfg["images"].clone();
        if !cfg.is_object() || (!values.is_object() && !values.is_null()) {
            self.failed = Some(
                self.language
                    .t("地图图片字段格式错误。", "Invalid map image configuration.")
                    .into(),
            );
            cx.notify();
            return;
        }
        self.shell.flow.show_images = true;
        self.shell.flow.images = Artwork::default();
        self.read_service(
            cx,
            move |a| {
                let mut thumbs = Vec::new();
                let mut failed = Vec::new();
                for slot in COVERS {
                    let Some(path) = values[slot.kind].as_str().filter(|s| !s.is_empty()) else {
                        thumbs.push(None);
                        continue;
                    };
                    match workflow::artwork(a, &project, path)
                        .map_err(support::invalid)
                        .and_then(|data| slot.encode(&data).map_err(support::invalid))
                        .map(|data| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, data)))
                    {
                        Ok(v) => thumbs.push(Some(v)),
                        Err(e) => {
                            thumbs.push(None);
                            failed.push(format!("{path} · {}", error_text(e)))
                        }
                    }
                }
                Ok((thumbs, failed))
            },
            |s, (thumbs, failed), _| {
                s.shell.flow.images.thumbs = thumbs;
                if !failed.is_empty() {
                    s.failed = Some(failed.join("\n"))
                }
            },
        )
    }
    pub(in crate::ui::shell) fn start_crop(
        &mut self,
        index: usize,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.read_service(
            cx,
            move |_| {
                if std::fs::metadata(&path).map_err(support::invalid)?.len() > 32 * 1024 * 1024 {
                    return Err(support::invalid("image.size"));
                }
                let image = read_image(&std::fs::read(path).map_err(support::invalid)?)?;
                Crop::new(image, COVERS[index], false)
            },
            |s, v, _| s.shell.flow.images.pending = Some(v),
        )
    }
    fn recrop(&mut self, slot: CoverSpec, cx: &mut Context<Self>) {
        let flow = &self.shell.flow;
        let Some(layout) = &flow.cities else {
            return;
        };
        let Some(path) = flow.image_config()["images"][slot.kind].as_str() else {
            return;
        };
        let (project, path) = (layout.project.clone(), path.to_owned());
        self.read_service(
            cx,
            move |a| {
                // The thumbnail has already been center-cropped for the launcher.
                // Reopen the project asset so legacy wide covers can still pan.
                let bytes = workflow::artwork(a, &project, &path).map_err(support::invalid)?;
                let image = read_image(&bytes)?;
                let encoded = (image.width(), image.height()) == slot.size;
                Crop::new(image, slot, encoded)
            },
            |s, v, _| s.shell.flow.images.pending = Some(v),
        )
    }
    pub(in crate::ui::shell) fn finish_crop(&mut self, cx: &mut Context<Self>) {
        let Some(crop) = &self.shell.flow.images.pending else {
            return;
        };
        let Some(project) = self.shell.flow.cities.as_ref().map(|v| v.project.clone()) else {
            return;
        };
        let (source, slot, view) = (crop.source.clone(), crop.slot, crop.view);
        self.service(
            cx,
            move |a| {
                let result = cropped(&source, slot, view);
                let encoded = image_bytes(&result)?;
                let path = workflow::import_artwork(a, &project, slot.kind, &encoded)
                    .map_err(support::invalid)?;
                Ok((
                    path,
                    Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, encoded)),
                ))
            },
            move |s, (path, thumb), _| {
                let flow = &mut s.shell.flow;
                let i = COVERS.iter().position(|v| v.kind == slot.kind).unwrap();
                let Some(config) = flow.edit_image_config() else {
                    return;
                };
                config["images"][slot.kind] = json!(path);
                flow.images.thumbs.resize(COVERS.len(), None);
                flow.images.thumbs[i] = Some(thumb);
                flow.images.pending = None;
            },
        )
    }
    fn pick_artwork(&self, index: usize, cx: &mut Context<Self>) {
        let q = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(self.language.t("选择图片", "Choose image").into()),
            },
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = q.await
                && let Some(file) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| s.start_crop(index, file, cx));
            }
        })
        .detach()
    }
    pub(in crate::ui::shell) fn artwork_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let flow = &self.shell.flow;
        let l = p.language;
        if let Some(crop) = &flow.images.pending {
            let slot = crop.slot;
            let frame = Rc::new(Cell::new(Bounds::<Pixels>::default()));
            let grab = frame.clone();
            let pan = frame.clone();
            let wheel = frame.clone();
            let image = div()
                .id("crop")
                .w_full()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .bg(rgb(p.bg))
                .cursor(CursorStyle::OpenHand)
                .child(cover_preview(
                    slot,
                    crop.preview.clone(),
                    Some((crop.view, frame)),
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        if !s.shell.working
                            && grab.get().contains(&e.position)
                            && let Some(c) = &mut s.shell.flow.images.pending
                        {
                            cx.stop_propagation();
                            c.drag = Some(xy(e.position));
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                    if !s.shell.working
                        && let Some(c) = &mut s.shell.flow.images.pending
                        && e.pressed_button == Some(MouseButton::Left)
                        && let Some(last) = c.drag
                    {
                        cx.stop_propagation();
                        let frame = pan.get().size;
                        let extent =
                            Vec2::new(frame.width.into(), frame.height.into()).max(Vec2::ONE);
                        c.view
                            .change((xy(e.position) - last) / extent, 1., Vec2::splat(0.5));
                        c.drag = Some(xy(e.position));
                        cx.notify();
                    }
                }))
                .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
                    let frame = wheel.get();
                    if !s.shell.working
                        && frame.contains(&e.position)
                        && let Some(c) = &mut s.shell.flow.images.pending
                    {
                        cx.stop_propagation();
                        let extent = Vec2::new(frame.size.width.into(), frame.size.height.into())
                            .max(Vec2::ONE);
                        let zoom = (f32::from(e.delta.pixel_delta(px(28.)).y) * 0.005).exp();
                        c.view
                            .change(Vec2::ZERO, zoom, xy(e.position - frame.origin) / extent);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|s, _, _, _| {
                        if let Some(c) = &mut s.shell.flow.images.pending {
                            c.drag = None
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|s, _, _, _| {
                        if let Some(c) = &mut s.shell.flow.images.pending {
                            c.drag = None
                        }
                    }),
                );
            let zoom = |z| {
                move |s: &mut Studio, _: &mut Window, cx: &mut Context<Studio>| {
                    if !s.shell.working
                        && let Some(c) = &mut s.shell.flow.images.pending
                    {
                        c.view.change(Vec2::ZERO, z, Vec2::splat(0.5));
                        cx.notify()
                    }
                }
            };
            return panel(p)
                .flex_1()
                .min_h_0()
                .items_center()
                .child(
                    row()
                        .flex_wrap()
                        .child(heading(title(slot, l)))
                        .child(muted(p, format!("{} × {} px", slot.size.0, slot.size.1))),
                )
                .child(muted(
                    p,
                    if slot.kind == "loadingBackdrop" {
                        l.t(
                            "拖动图片平移，滚轮缩放。浅色区域表示标题和提示的大致位置。",
                            "Drag to pan and scroll to zoom. Light bands mark the approximate title and tip positions.",
                        )
                    } else {
                        l.t(
                            "拖动图片平移，滚轮缩放。暗区在游戏里会被遮挡。",
                            "Drag to pan and scroll to zoom. Shaded areas are covered in the game.",
                        )
                    },
                ))
                .child(image)
                .child(
                    row()
                        .max_w_full()
                        .flex_wrap()
                        .justify_center()
                        .flex_none()
                        .child(ctl("smaller", "−", false, cx, zoom(1. / 1.2)))
                        .child(
                            muted(p, format!("{:.0}%", crop.view.zoom * 100.))
                                .w(px(52.))
                                .text_center(),
                        )
                        .child(ctl("larger", "+", false, cx, zoom(1.2)))
                        .child(ctl(
                            "reset-crop",
                            l.t("重置", "Reset"),
                            false,
                            cx,
                            |s, _, cx| {
                                if !s.shell.working
                                    && let Some(c) = &mut s.shell.flow.images.pending
                                {
                                    c.view = View::new(c.view.size, c.view.target);
                                    c.drag = None;
                                    cx.notify();
                                }
                            },
                        ))
                        .child(ctl(
                            "cancel-crop",
                            l.t("取消", "Cancel"),
                            false,
                            cx,
                            |s, _, cx| {
                                if !s.shell.working {
                                    s.shell.flow.images.pending = None;
                                    cx.notify()
                                }
                            },
                        ))
                        .child(ctl(
                            "crop-now",
                            l.t("确认裁剪", "Apply crop"),
                            true,
                            cx,
                            |s, _, cx| s.finish_crop(cx),
                        )),
                );
        }
        let mut cards = row().items_start().flex_wrap().gap_3();
        for (i, slot) in COVERS.into_iter().enumerate() {
            let path = flow.image_config()["images"][slot.kind]
                .as_str()
                .filter(|s| !s.is_empty());
            let mut display = div()
                .id(("slot-preview", i))
                .relative()
                .flex()
                .items_center()
                .w_full()
                .h(px(190.))
                .flex_none()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(p.line))
                .overflow_hidden()
                .bg(rgb(p.bg))
                .when(!self.shell.working, |d| {
                    d.cursor_pointer().map(crate::ui::pressable)
                        .on_click(cx.listener(move |s, _, _, cx| s.pick_artwork(i, cx)))
                });
            let available = flow.images.thumbs.get(i).is_some_and(Option::is_some);
            if let Some(Some(image)) = flow.images.thumbs.get(i) {
                display = display.child(cover_preview(slot, image.clone(), None))
            } else {
                display = display.child(
                    stack()
                        .gap_1()
                        .items_center()
                        .text_color(rgb(p.muted))
                        .child(Icon::default().path("lucide/Image.svg").size(px(22.)))
                        .child(muted(p, l.t("点击或拖入图片", "Click or drop an image"))),
                )
            }
            let disabled = self.shell.working || path.is_none();
            cards = cards.child(
                panel(p)
                    .image_drop(ImageSlot::Image, cx, move |s, files, _, cx| s.start_crop(i, files[0].clone(), cx))
                    .w(relative(0.319))
                    .min_w(px(242.))
                    .max_w_full()
                    .flex_grow()
                    .p_2()
                    .gap_2()
                    .child(
                        row()
                            .flex_wrap()
                            .justify_between()
                            .child(heading(title(slot, l)))
                            .child(muted(p, format!("{} × {} px", slot.size.0, slot.size.1))),
                    )
                    .child(display)
                    .child(
                        row()
                            .when_some(path, |r, path| {
                                r.child(
                                    path_text(p, ("slot-image-path", i), path)
                                        .text_color(rgb(p.muted)),
                                )
                            })
                            .when(path.is_none(), |r| {
                                r.child(
                                    muted(p, l.t("使用构建默认图", "Builder default image"))
                                        .min_w_0()
                                        .truncate(),
                                )
                            }),
                    )
                    .child(
                        row()
                            .flex_wrap()
                            .child(ctl(
                                ("replace", i),
                                l.t("选择图片", "Choose image"),
                                false,
                                cx,
                                move |s, _, cx| {
                                    if !s.shell.working {
                                        s.pick_artwork(i, cx);
                                    }
                                },
                            ))
                            .child(
                                ctl(
                                    ("recrop", i),
                                    l.t("裁剪", "Crop"),
                                    false,
                                    cx,
                                    move |s, _, cx| {
                                        if !s.shell.working && available {
                                            s.recrop(slot, cx)
                                        }
                                    },
                                )
                                .when(!available || self.shell.working, |c| {
                                    c.opacity(0.45).cursor_default()
                                }),
                            )
                            .child(
                                ctl(
                                    ("clear", i),
                                    l.t("恢复默认", "Reset"),
                                    false,
                                    cx,
                                    move |s, _, cx| {
                                        if !disabled && !s.shell.working {
                                            let f = &mut s.shell.flow;
                                            if let Some(images) = f
                                                .edit_image_config()
                                                .and_then(|v| v["images"].as_object_mut())
                                            {
                                                images.remove(slot.kind);
                                            }
                                            if let Some(v) = f.images.thumbs.get_mut(i) {
                                                *v = None
                                            }
                                            cx.notify()
                                        }
                                    },
                                )
                                .when(disabled, |d| d.opacity(0.45).cursor_default()),
                            ),
                    ),
            )
        }
        stack().flex_1().gap_3().child(muted(p,l.t(
            "三张封面可分别上传。预览按游戏内可见范围显示，地图透视图由地形自动生成。",
            "Upload each cover separately. Previews show the in-game framing. The isometric view is generated from terrain."
        )))
            .child(scroll("map-art").child(cards))
    }
}

#[cfg(test)]
mod tests {
    use super::{COVERS, DynamicImage, Vec2, View, cropped, dims};

    #[test]
    fn map_cover_crop_anchors_zoom_and_accumulates_subpixel_drag() {
        let mut v = View::new(Vec2::new(400., 200.), Vec2::new(2., 1.));
        let anchor = Vec2::new(0.25, 0.75);
        v.change(Vec2::ZERO, 2., anchor);
        assert_eq!(v.region(), (Vec2::new(50., 75.), Vec2::new(200., 100.)));
        for _ in 0..20 {
            v.change(Vec2::new(1. / 1000., 0.), 1., Vec2::splat(0.5));
        }
        assert_eq!(v.region().0, Vec2::new(46., 75.));
        v.change(Vec2::splat(3.), 1., anchor);
        assert_eq!(v.region().0, Vec2::ZERO);
        v.change(Vec2::splat(-3.), 1., anchor);
        assert_eq!(v.region().0, Vec2::new(200., 100.));
    }

    #[test]
    fn map_cover_crop_matches_display_and_encoded_png() {
        let image = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(640, 400, |x, _| {
            if x < 320 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        }));
        for slot in COVERS {
            let view = View::new(Vec2::new(640., 400.), dims(slot.display));
            assert!(
                (view.span().x / view.span().y - dims(slot.display).x / dims(slot.display).y).abs()
                    < 0.01
            );
            for (sign, channel) in [(1., 0), (-1., 2)] {
                let mut moved = view;
                moved.change(Vec2::splat(sign), 3., Vec2::splat(0.5));
                let result = cropped(&image, slot, moved);
                assert_eq!((result.width(), result.height()), slot.size);
                assert_eq!(
                    result
                        .to_rgba8()
                        .get_pixel(result.width() / 2, result.height() / 2)[channel],
                    255
                );
                let encoded = View::new(dims(slot.size), dims(slot.size));
                assert_eq!(encoded.region(), (Vec2::ZERO, dims(slot.size)));
            }
        }
    }
}
