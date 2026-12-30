use super::*;
use image::{DynamicImage, ImageFormat};
use std::io::Cursor;

#[derive(Clone, Copy)]
struct Slot {
    key: &'static str,
    zh: &'static str,
    en: &'static str,
    w: u32,
    h: u32,
}
const SLOTS: [Slot; 3] = [
    Slot {
        key: "thumb",
        zh: "地区卡片封面",
        en: "Region card cover",
        w: 640,
        h: 400,
    },
    Slot {
        key: "loadingBackdrop",
        zh: "进入城市背景",
        en: "City entry backdrop",
        w: 1280,
        h: 720,
    },
    Slot {
        key: "browseSellSheet",
        zh: "区域浏览大图",
        en: "Region browse image",
        w: 1280,
        h: 720,
    },
];
struct Crop {
    slot: Slot,
    source: Arc<DynamicImage>,
    preview: Arc<gpui::Image>,
    zoom: f32,
    center: Vec2,
    drag: Option<Vec2>,
}
fn region(size: Vec2, slot: Slot, zoom: f32, center: Vec2) -> (Vec2, Vec2) {
    let target = Vec2::new(slot.w as f32, slot.h as f32);
    let span = (target * (size / target).min_element() / zoom)
        .round()
        .max(Vec2::ONE)
        .min(size);
    let origin = (center * size - span * 0.5)
        .round()
        .clamp(Vec2::ZERO, size - span);
    (origin, span)
}
impl Crop {
    fn size(&self) -> Vec2 {
        Vec2::new(self.source.width() as f32, self.source.height() as f32)
    }
    fn change(&mut self, delta: Vec2, z: f32) {
        let size = self.size();
        self.zoom = (self.zoom * z).clamp(1., 12.);
        let (_, span) = region(size, self.slot, self.zoom, self.center);
        self.center -= delta * (span.x / 480.) / size;
        let (start, span) = region(size, self.slot, self.zoom, self.center);
        self.center = (start + span * 0.5) / size;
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
fn cropped(im: &DynamicImage, slot: Slot, zoom: f32, center: Vec2) -> DynamicImage {
    let (o, d) = region(
        Vec2::new(im.width() as f32, im.height() as f32),
        slot,
        zoom,
        center,
    );
    im.crop_imm(o.x as u32, o.y as u32, d.x as u32, d.y as u32)
        .resize_exact(slot.w, slot.h, image::imageops::FilterType::Lanczos3)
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
        self.service(
            cx,
            move |a| {
                let mut thumbs = Vec::new();
                let mut failed = Vec::new();
                for slot in SLOTS {
                    let Some(path) = values[slot.key].as_str().filter(|s| !s.is_empty()) else {
                        thumbs.push(None);
                        continue;
                    };
                    match workflow::artwork(a, &project, path)
                        .map_err(support::invalid)
                        .and_then(|data| preview(&read_image(&data)?))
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
        self.service(
            cx,
            move |_| {
                if std::fs::metadata(&path).map_err(support::invalid)?.len() > 32 * 1024 * 1024 {
                    return Err(support::invalid("image.size"));
                }
                let image = read_image(&std::fs::read(path).map_err(support::invalid)?)?;
                Ok(Crop {
                    slot: SLOTS[index],
                    preview: preview(&image)?,
                    source: Arc::new(image),
                    zoom: 1.,
                    center: Vec2::splat(0.5),
                    drag: None,
                })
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
        let (source, slot, zoom, center) = (crop.source.clone(), crop.slot, crop.zoom, crop.center);
        self.service(
            cx,
            move |a| {
                let result = cropped(&source, slot, zoom, center);
                let path = workflow::import_artwork(a, &project, slot.key, &image_bytes(&result)?)
                    .map_err(support::invalid)?;
                Ok((path, preview(&result)?))
            },
            move |s, (path, thumb), _| {
                let flow = &mut s.shell.flow;
                let i = SLOTS.iter().position(|v| v.key == slot.key).unwrap();
                let Some(config) = flow.edit_image_config() else {
                    return;
                };
                config["images"][slot.key] = json!(path);
                flow.images.thumbs.resize(3, None);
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
            let size = crop.size();
            let (origin, span) = region(size, slot, crop.zoom, crop.center);
            let scale = 480. / span.x;
            let image = div()
                .id("crop")
                .relative()
                .flex_none()
                .overflow_hidden()
                .w(px(480.))
                .h(px(480. * slot.h as f32 / slot.w as f32))
                .bg(rgb(p.bg))
                .cursor_pointer()
                .child(
                    img(crop.preview.clone())
                        .absolute()
                        .left(px(-origin.x * scale))
                        .top(px(-origin.y * scale))
                        .w(px(size.x * scale))
                        .h(px(size.y * scale)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, e: &MouseDownEvent, _, _| {
                        if let Some(c) = &mut s.shell.flow.images.pending {
                            c.drag = Some(xy(e.position))
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                    if s.shell.working {
                        return;
                    }
                    if let Some(c) = &mut s.shell.flow.images.pending
                        && e.dragging()
                        && let Some(last) = c.drag
                    {
                        c.change(xy(e.position) - last, 1.);
                        c.drag = Some(xy(e.position));
                        cx.notify()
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
                        c.change(Vec2::ZERO, z);
                        cx.notify()
                    }
                }
            };
            return panel(p)
                .flex_1()
                .items_center()
                .justify_center()
                .child(heading(l.t(slot.zh, slot.en)))
                .child(muted(
                    p,
                    l.t("拖动图片调整裁剪范围", "Drag the image to adjust the crop"),
                ))
                .child(image)
                .child(
                    row()
                        .child(ctl("smaller", "−", false, cx, zoom(0.85)))
                        .child(muted(p, format!("{:.0}%", crop.zoom * 100.)))
                        .child(ctl("larger", "+", false, cx, zoom(1.18)))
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
        for (i, slot) in SLOTS.into_iter().enumerate() {
            let path = flow.image_config()["images"][slot.key]
                .as_str()
                .filter(|s| !s.is_empty());
            let mut display = row()
                .id(("slot-preview", i))
                .absolute()
                .inset_0()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(p.line))
                .overflow_hidden()
                .bg(rgb(p.surface))
                .when(!self.shell.working, |d| {
                    d.cursor_pointer()
                        .on_click(cx.listener(move |s, _, _, cx| s.pick_artwork(i, cx)))
                });
            if let Some(Some(image)) = flow.images.thumbs.get(i) {
                display = display.child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            } else {
                display = display.child(
                    stack()
                        .gap_1()
                        .items_center()
                        .text_color(rgb(p.muted))
                        .child(Icon::default().path("lucide/Image.svg").size(px(22.)))
                        .child(muted(p, l.t("上传图片", "Upload image"))),
                )
            }
            let disabled = self.shell.working || path.is_none();
            cards = cards.child(
                panel(p)
                    .w(relative(0.319))
                    .min_w(px(240.))
                    .max_w_full()
                    .flex_grow()
                    .p_2()
                    .gap_2()
                    .child(
                        row()
                            .flex_wrap()
                            .justify_between()
                            .child(heading(l.t(slot.zh, slot.en)))
                            .child(muted(p, format!("{} × {} px", slot.w, slot.h))),
                    )
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .flex_none()
                            .pb(relative(slot.h as f32 / slot.w as f32))
                            .child(display),
                    )
                    .child(
                        row()
                            .justify_between()
                            .child(
                                muted(
                                    p,
                                    path.unwrap_or_else(|| {
                                        l.t("使用构建默认图", "Builder default image")
                                    })
                                    .to_owned(),
                                )
                                .min_w_0()
                                .truncate(),
                            )
                            .child(
                                ctl(
                                    ("clear", i),
                                    l.t("恢复构建默认", "Use builder default"),
                                    false,
                                    cx,
                                    move |s, _, cx| {
                                        if !disabled && !s.shell.working {
                                            let f = &mut s.shell.flow;
                                            if let Some(images) = f
                                                .edit_image_config()
                                                .and_then(|v| v["images"].as_object_mut())
                                            {
                                                images.remove(slot.key);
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
            "区域选择卡片、进入城市背景和区域浏览大图由作者上传，随项目打包；地区正交透视图仍由构建器根据地形生成，不会复制到这些槽位。",
            "The author uploads the region card cover, city entry backdrop and region browse image. They ship with the project. The builder generates the isometric view separately from the terrain."
        )))
            .child(scroll("map-art").child(cards))
    }
}
