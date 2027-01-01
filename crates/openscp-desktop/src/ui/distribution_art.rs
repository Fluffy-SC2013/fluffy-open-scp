//! Both the project publisher and legacy converter keep their own image
//! contracts. The UI shares only thumbnails, captions and ordering.
use super::*;
use base64::Engine;
type Preview = Option<Arc<gpui::Image>>;
struct Image {
    path: String,
    caption: BTreeMap<String, String>,
    preview: Preview,
}
#[derive(Default)]
pub(super) struct Images {
    avatar: Option<Image>,
    gallery: Vec<Image>,
}
struct Slide {
    image: Image,
    zh: Entity<InputState>,
    en: Entity<InputState>,
}
#[derive(Default)]
pub(super) struct Artwork {
    avatar: Option<Image>,
    gallery: Vec<Slide>,
    pub(super) cursor: usize,
    strip: ScrollHandle,
    focus: std::cell::OnceCell<FocusHandle>,
}
fn thumbnail(data: &str) -> Preview {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.split_once(',')?.1)
        .ok()?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    if width == 0 || height == 0 || width.max(height) > 4096 {
        return None;
    }
    let decoded = image::load_from_memory(&bytes).ok()?.thumbnail(1152, 768);
    let mut out = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        out.into_inner(),
    )))
}
fn project_image(
    a: &Services,
    project: &str,
    file: &str,
    import: bool,
) -> Result<Value, CommandError> {
    let action = if import {
        "import-mod-image"
    } else {
        "read-mod-image"
    };
    let payload = if import {
        json!({"path":file})
    } else {
        json!({"asset":file})
    };
    a.block_on(code_flow(
        &a.state,
        FlowRequest {
            project: project.into(),
            action: action.into(),
            payload,
        },
    ))
}
pub(super) fn read(a: &Services, project: &str, pictures: &Value) -> Images {
    let get = |path: &str, caption: BTreeMap<String, String>| {
        let preview = project_image(a, project, path, false)
            .ok()
            .and_then(|v| thumbnail(string(&v["data"])));
        Image {
            path: path.into(),
            caption,
            preview,
        }
    };
    Images {
        avatar: pictures["avatar"].as_str().map(|v| get(v, BTreeMap::new())),
        gallery: array(&pictures["gallery"])
            .iter()
            .map(|item| {
                get(
                    string(&item["path"]),
                    serde_json::from_value(item["caption"].clone()).unwrap_or_default(),
                )
            })
            .collect(),
    }
}
impl Slide {
    fn new(image: Image, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let zh = field(
            w,
            cx,
            image.caption.get("zh-CN").cloned().unwrap_or_default(),
        );
        let en = field(
            w,
            cx,
            image.caption.get("en-US").cloned().unwrap_or_default(),
        );
        Self { image, zh, en }
    }
    fn json(&self, cx: &App) -> Value {
        let mut caption = self.image.caption.clone();
        for (key, v) in [("zh-CN", &self.zh), ("en-US", &self.en)] {
            let text = val(v, cx);
            if text.trim().is_empty() {
                caption.remove(key);
            } else {
                caption.insert(key.into(), text);
            }
        }
        json!({"path":self.image.path,"caption":caption})
    }
}
fn active(s: &mut Studio, project: bool) -> &mut Artwork {
    let d = library(s);
    if project {
        &mut d.project.as_mut().unwrap().art
    } else {
        &mut d.convert.art
    }
}
fn tile(item: &Image, p: Palette) -> Div {
    let preview = row()
        .w(px(100.))
        .h(px(66.))
        .bg(rgb(p.bg))
        .justify_center()
        .rounded(px(4.))
        .flex_none();
    if let Some(pic) = &item.preview {
        preview.child(img(pic.clone()).size_full().object_fit(ObjectFit::Contain))
    } else {
        preview.child(muted(p, p.language.t("不可用", "Unavailable")))
    }
}
impl Studio {
    // ModPresentationForm.vue is shared by distribution settings and the road series editor.
    pub(in crate::ui::shell) fn presentation_layout(
        project: bool,
        p: Palette,
        busy: bool,
        avatar: Option<(String, Div)>,
        upload: Div,
        add: Stateful<Div>,
        slides: Vec<Div>,
        cx: &Context<Studio>,
        receive: impl Fn(&mut Studio, bool, Vec<PathBuf>, &mut Window, &mut Context<Studio>)
        + Copy
        + 'static,
    ) -> Div {
        Self::artwork_layout(
            project,
            p,
            busy,
            avatar,
            upload,
            add,
            slides.len(),
            slides,
            cx,
            receive,
        )
    }
    fn artwork_layout(
        project: bool,
        p: Palette,
        busy: bool,
        avatar: Option<(String, Div)>,
        upload: Div,
        add: Stateful<Div>,
        count: usize,
        slides: Vec<Div>,
        cx: &Context<Studio>,
        receive: impl Fn(&mut Studio, bool, Vec<PathBuf>, &mut Window, &mut Context<Studio>)
        + Copy
        + 'static,
    ) -> Div {
        let l = p.language;
        let mut lead = stack().flex_none().gap_1();
        if project {
            lead=lead.border_t_1().border_color(rgb(p.line)).pt_4()
            .child(heading(l.t("模组展示信息","Mod presentation")))
            .child(muted(p,l.t("可选图标及最多 32 张图库图片。支持 PNG、JPG、WebP，单张不超过 8 MiB、4096×4096。图片、顺序及说明自动保存，重新构建后随 SCMOD 打包。名称、作者及介绍使用本项目的 package.json。","Add an optional icon and up to 32 gallery images. PNG, JPG and WebP files can be up to 8 MiB and 4096×4096 each. Images, captions and order save automatically. Rebuild to include them in SCMOD. The name, author and description come from package.json.")));
        }
        let mut icon = stack()
            .w(px(200.))
            .max_w_full()
            .gap_2()
            .flex_none()
            .child(heading(l.t("模组图标", "Mod icon")).text_size(px(12.)));
        let image_box = row()
            .size(px(88.))
            .justify_center()
            .rounded(crate::ui::control_radius())
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.bg));
        if let Some((filename, thumbnail)) = avatar {
            icon = icon
                .child(image_box.child(thumbnail.size_full()))
                .child(muted(p, filename).truncate());
        } else {
            icon = icon.child(
                image_box.child(
                    gpui_component::Icon::default()
                        .path("lucide/Image.svg")
                        .size(px(20.))
                        .text_color(rgb(p.muted)),
                ),
            );
        }
        icon = icon
            .child(upload)
            .child(muted(p, l.t("可拖入一张图片", "Or drop an image here")));
        let full = count >= 32;
        let mut panel = stack().gap_2().flex_1().child(
            row()
                .flex_wrap()
                .child(
                    heading(format!("{} ({}/32)", l.t("图库", "Gallery"), count))
                        .text_size(px(12.))
                        .flex_1(),
                )
                .child(
                    add.when(full || busy, |d| d.opacity(0.45).cursor_default())
                        .debug_selector(|| "studio-dist-gallery".into()),
                ),
        );
        if slides.is_empty() {
            panel = panel.child(
                stack()
                    .flex_none()
                    .h(px(110.))
                    .gap_2()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .rounded(crate::ui::control_radius())
                    .border_color(rgb(p.line))
                    .child(
                        gpui_component::Icon::default()
                            .path("lucide/Image.svg")
                            .size(px(18.))
                            .text_color(rgb(p.muted)),
                    )
                    .child(muted(
                        p,
                        l.t(
                            "拖入图片，或点击“添加图库图片”。",
                            "Drop images here or choose Add gallery images.",
                        ),
                    )),
            );
        }
        panel = panel.children(slides);
        lead.child(
            row()
                .items_start()
                .gap_4()
                .flex_wrap()
                .mt_3()
                .child(
                    icon.debug_selector(|| "image-drop-icon".into())
                        .when(!busy, |d| {
                            d.image_drop(ImageSlot::Artwork, cx, move |s, files, w, cx| {
                                receive(s, true, files, w, cx)
                            })
                        }),
                )
                .child(
                    panel
                        .min_w(px(250.))
                        .max_w_full()
                        .debug_selector(|| "image-drop-gallery".into())
                        .when(!busy, |d| {
                            d.image_drop(ImageSlot::Gallery(count), cx, move |s, files, w, cx| {
                                receive(s, false, files, w, cx)
                            })
                        }),
                ),
        )
    }
}
impl Artwork {
    pub(super) fn mount(images: Images, w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            avatar: images.avatar,
            gallery: images
                .gallery
                .into_iter()
                .map(|im| Slide::new(im, w, cx))
                .collect(),
            ..Default::default()
        }
    }
    pub(super) fn json(&self, cx: &App) -> Value {
        json!({"avatar":self.avatar.as_ref().map(|a|&a.path),"gallery":self.gallery.iter().map(|v|v.json(cx)).collect::<Vec<_>>()})
    }
    pub(super) fn view(&self, project: bool, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let avatar = self
            .avatar
            .as_ref()
            .map(|im| (filename(&im.path).to_owned(), tile(im, p)));
        let mut upload = row().flex_wrap().child(
            ctl(
                "dist-avatar",
                l.t("上传图标", "Upload icon"),
                false,
                cx,
                move |s, w, cx| {
                    if !busy {
                        s.artwork_files(project, true, None, w, cx)
                    }
                },
            )
            .when(busy, |v| v.opacity(0.45).cursor_default())
            .debug_selector(|| "studio-dist-icon".into()),
        );
        if self.avatar.is_some() {
            upload = upload.child(
                ctl(
                    "dist-no-avatar",
                    l.t("移除图标", "Remove icon"),
                    false,
                    cx,
                    move |s, w, cx| {
                        if !busy && !s.shell.working {
                            active(s, project).avatar = None;
                            if project {
                                s.schedule_distribution_save(w, cx);
                            }
                            cx.notify()
                        }
                    },
                )
                .debug_selector(|| "studio-dist-remove-icon".into()),
            );
        }
        let full = self.gallery.len() >= 32;
        let add = ctl(
            "dist-gallery",
            l.t("添加图库图片", "Add gallery images"),
            false,
            cx,
            move |s, w, cx| {
                if !full && !busy {
                    s.artwork_files(project, false, None, w, cx)
                }
            },
        )
        .flex_row_reverse()
        .child("+");
        let slides = self.carousel(project, p, busy, cx).into_iter().collect();
        Studio::artwork_layout(
            project,
            p,
            busy,
            avatar,
            upload,
            add,
            self.gallery.len(),
            slides,
            cx,
            move |s, avatar, files, w, cx| s.artwork_files(project, avatar, Some(files), w, cx),
        )
    }
    fn select(&mut self, index: usize) {
        self.cursor = index.min(self.gallery.len().saturating_sub(1));
        if self.gallery.len() > 1 {
            self.strip.scroll_to_item(self.cursor);
        }
    }
    fn step(&mut self, delta: isize) {
        let n = self.gallery.len();
        if n > 1 {
            self.select((self.cursor as isize + delta).rem_euclid(n as isize) as usize);
        }
    }
    // ModGalleryCarousel.vue. Only navigation wraps. Reordering follows the
    // image, and removal retains the same slot or the nearest surviving one.
    fn carousel(&self, project: bool, p: Palette, busy: bool, cx: &Context<Studio>) -> Option<Div> {
        let l = p.language;
        let n = self.gallery.len();
        let i = self.cursor.min(n.saturating_sub(1));
        let slide = self.gallery.get(i)?;
        let focus = self.focus.get_or_init(|| cx.focus_handle()).clone();
        let nav = |delta: isize| {
            let (name, icon, hint) = if delta < 0 {
                (
                    "gallery-prev",
                    "ChevronLeft",
                    l.t("上一张", "Previous image"),
                )
            } else {
                ("gallery-next", "ChevronRight", l.t("下一张", "Next image"))
            };
            row()
                .id(name)
                .debug_selector(move || name.into())
                .flex_none()
                .w(px(30.))
                .h(px(28.))
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface))
                .child(
                    gpui_component::Icon::default()
                        .path(format!("lucide/{icon}.svg"))
                        .size(px(16.)),
                )
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(hint)
                        .rounded(crate::ui::control_radius())
                        .build(w, cx)
                })
                .when(n < 2, |v| v.opacity(0.45))
                .when(n > 1, |v| {
                    v.cursor_pointer()
                        .map(crate::ui::pressable)
                        .hover(move |v| v.bg(rgb(p.hover)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            active(s, project).step(delta);
                            cx.notify()
                        }))
                })
        };
        let stage = div()
            .id("gallery-stage")
            .debug_selector(|| "gallery-stage".into())
            .relative()
            .flex_1()
            .min_w_0()
            .max_h(px(430.))
            .border_1()
            .rounded(px(4.))
            .overflow_hidden()
            .bg(rgb(p.bg))
            .border_color(rgb(p.line))
            .track_focus(&focus)
            .focus(move |v| v.border_color(rgb(p.primary)))
            .on_click(move |_, w, _| w.focus(&focus))
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                let by = match event.keystroke.key.as_str() {
                    "left" => -1,
                    "right" => 1,
                    _ => return,
                };
                w.prevent_default();
                cx.stop_propagation();
                active(s, project).step(by);
                cx.notify()
            }))
            .child(div().w_full().pb(relative(9. / 16.)))
            .when_some(slide.image.preview.clone(), |v, pic| {
                v.child(
                    div()
                        .absolute()
                        .inset_0()
                        .debug_selector(move || format!("gallery-preview-{i}"))
                        .child(img(pic).size_full().object_fit(ObjectFit::Contain)),
                )
            })
            .when(slide.image.preview.is_none(), |v| {
                v.child(
                    row()
                        .absolute()
                        .inset_0()
                        .justify_center()
                        .child(muted(p, l.t("预览不可用", "Preview unavailable"))),
                )
            });
        let main = stack()
            .flex_1()
            .min_w(px(490.))
            .max_w_full()
            .gap_2()
            .child(row().gap(px(4.)).child(nav(-1)).child(stage).child(nav(1)))
            .child(
                row()
                    .justify_center()
                    .child(muted(p, format!("{} / {n}", i + 1))),
            );
        let mut side = panel(p).flex_1().min_w(px(280.)).max_w_full().gap_2();
        if n > 1 {
            let mut strip = row()
                .id("gallery-strip")
                .flex_none()
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&self.strip)
                .p(px(3.))
                .gap(px(4.));
            for (j, entry) in self.gallery.iter().enumerate() {
                strip = strip.child(
                    row()
                        .id(("gallery-thumb", j))
                        .debug_selector(move || format!("gallery-thumb-{j}"))
                        .flex_none()
                        .w(px(56.))
                        .h(px(28.))
                        .p(px(2.))
                        .justify_center()
                        .rounded(px(4.))
                        .bg(rgb(p.bg))
                        .border_1()
                        .border_color(rgb(if j == i { p.primary } else { p.line }))
                        .cursor_pointer()
                        .map(crate::ui::pressable)
                        .map(|v| {
                            if let Some(pic) = entry.image.preview.clone() {
                                v.child(img(pic).size_full().object_fit(ObjectFit::Cover))
                            } else {
                                v.child((j + 1).to_string())
                            }
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            active(s, project).select(j);
                            cx.notify()
                        })),
                );
            }
            side = side.child(strip)
        }
        for (lang, input) in [("zh-CN", &slide.zh), ("en-US", &slide.en)] {
            side = side.child(
                stack()
                    .gap_1()
                    .child(muted(
                        p,
                        if l.0 {
                            format!("Image {} caption ({lang})", i + 1)
                        } else {
                            format!("图片 {} 说明（{lang}）", i + 1)
                        },
                    ))
                    .child(
                        div()
                            .debug_selector(move || format!("gallery-caption-{lang}"))
                            .child(Input::new(input).disabled(busy)),
                    ),
            );
        }
        let mut actions = row().flex_wrap();
        for (id, label, delta, enabled) in [
            ("gallery-up", l.t("上移", "Move up"), -1isize, i > 0),
            ("gallery-down", l.t("下移", "Move down"), 1, i + 1 < n),
            ("gallery-remove", l.t("移除", "Remove"), 0, true),
        ] {
            actions = actions.child(
                ctl(id, label, false, cx, move |s, w, cx| {
                    if busy || !enabled || s.shell.working {
                        return;
                    }
                    let art = active(s, project);
                    if i >= art.gallery.len() {
                        return;
                    }
                    let target = i.saturating_add_signed(delta);
                    if delta == 0 {
                        art.gallery.remove(i);
                    } else if target < art.gallery.len() {
                        art.gallery.swap(i, target);
                    }
                    art.select(target);
                    if project {
                        s.schedule_distribution_save(w, cx)
                    }
                    cx.notify()
                })
                .debug_selector(move || id.into())
                .when(!enabled || busy, |v| v.opacity(0.45).cursor_default()),
            );
        }
        Some(
            row()
                .items_start()
                .flex_wrap()
                .gap(px(16.))
                .flex_none()
                .child(main)
                .child(side.child(actions)),
        )
    }
    pub(super) fn watch_captions(&self, w: &mut Window, cx: &mut Context<Studio>) {
        for slide in &self.gallery {
            slide.watch(w, cx);
        }
    }
}
impl Slide {
    fn watch(&self, w: &mut Window, cx: &mut Context<Studio>) {
        for input in [&self.zh, &self.en] {
            Studio::watch_distribution_input(input, w, cx);
        }
    }
}
impl Studio {
    pub(super) fn artwork_files(
        &mut self,
        project: bool,
        avatar: bool,
        dropped: Option<Vec<PathBuf>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let owner = project.then(|| library(self).project.as_ref().unwrap().project.clone());
        let q = crate::ui::path_dialog::pick_or_drop(
            cx,
            dropped,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: !avatar,
                prompt: Some(l.t("选择图片", "Select artwork").into()),
            },
            &["png", "jpg", "jpeg", "webp"],
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = q.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    if project && library(s).project.as_ref().map(|v| &v.project) != owner.as_ref()
                    {
                        return;
                    }
                    if !avatar && active(s, project).gallery.len() + paths.len() > 32 {
                        s.failed = Some(
                            l.t(
                                "画廊最多包含 32 张图片。",
                                "A gallery supports up to 32 images.",
                            )
                            .into(),
                        );
                        cx.notify();
                        return;
                    }
                    let project_owner = owner.clone();
                    s.distribution_job(
                        w,
                        cx,
                        move |a| {
                            let mut items = Vec::new();
                            for path in paths {
                                let path = path.display().to_string();
                                let (name, data) = if let Some(owner) = &owner {
                                    let file = project_image(a, owner, &path, true)?;
                                    (string(&file["asset"]).to_owned(), file)
                                } else {
                                    (
                                        path.clone(),
                                        a.block_on(convert::distribution_convert_image(path))?,
                                    )
                                };
                                let preview =
                                    thumbnail(string(&data["data"])).ok_or_else(|| {
                                        invalid(l.t(
                                            "无法预览图片。请选择 4096 像素以内的图片。",
                                            "Use a readable image of at most 4096 pixels per side.",
                                        ))
                                    })?;
                                items.push(Image {
                                    path: name,
                                    caption: BTreeMap::new(),
                                    preview: Some(preview),
                                });
                            }
                            Ok(items)
                        },
                        move |s, items, w, cx| {
                            if project
                                && library(s).project.as_ref().map(|v| &v.project)
                                    != project_owner.as_ref()
                            {
                                return;
                            }
                            let art = active(s, project);
                            for item in items {
                                if avatar {
                                    art.avatar = Some(item)
                                } else if !art.gallery.iter().any(|g| g.image.path == item.path) {
                                    let slide = Slide::new(item, w, cx);
                                    if project {
                                        slide.watch(w, cx);
                                    }
                                    art.gallery.push(slide)
                                }
                            }
                            if project {
                                s.schedule_distribution_save(w, cx);
                            }
                        },
                    );
                });
            }
        })
        .detach()
    }
}

#[cfg(all(test, feature = "overview-tests"))]
pub(super) fn test_images(w: &mut Window, cx: &mut Context<Studio>) -> Artwork {
    fn sample(path: &str, color: [u8; 4]) -> Image {
        let mut buffer = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(64, 32, image::Rgba(color))
            .write_to(&mut buffer, image::ImageFormat::Png)
            .unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(buffer.into_inner());
        let preview = thumbnail(&format!("data:image/png;base64,{encoded}")).expect("PNG preview");
        Image {
            path: path.into(),
            caption: BTreeMap::from([("fr-FR".to_owned(), "autre".to_owned())]),
            preview: Some(preview),
        }
    }
    Artwork::mount(
        Images {
            avatar: Some(sample("avatar.png", [40, 70, 100, 255])),
            gallery: vec![
                sample("one.png", [190, 52, 35, 255]),
                sample("two.png", [10, 120, 60, 255]),
                sample("three.png", [40, 77, 192, 255]),
            ],
        },
        w,
        cx,
    )
}
