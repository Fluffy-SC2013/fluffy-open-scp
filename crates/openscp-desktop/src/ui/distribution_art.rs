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
    let decoded = image::load_from_memory(&bytes).ok()?.thumbnail(200, 130);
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
                caption.insert(key.into(), text.trim().to_owned());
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
            .rounded_md()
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
        icon = icon.child(upload);
        let full = slides.len() >= 32;
        let mut panel = stack().gap_2().flex_1().child(
            row()
                .flex_wrap()
                .child(
                    heading(format!("{} ({}/32)", l.t("图库", "Gallery"), slides.len()))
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
                    .rounded_md()
                    .border_color(rgb(p.line))
                    .child(
                        gpui_component::Icon::default()
                            .path("lucide/Image.svg")
                            .size(px(18.))
                            .text_color(rgb(p.muted)),
                    )
                    .child(muted(
                        p,
                        l.t("尚未添加图库图片。", "No gallery images yet."),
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
                .child(icon)
                .child(panel.min_w(px(250.)).max_w_full()),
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
                move |s, w, cx| s.artwork_files(project, true, w, cx),
            )
            .debug_selector(|| "studio-dist-icon".into()),
        );
        if self.avatar.is_some() {
            upload = upload.child(ctl(
                "dist-no-avatar",
                l.t("移除图标", "Remove icon"),
                false,
                cx,
                move |s, w, cx| {
                    if !s.shell.working {
                        active(s, project).avatar = None;
                        if project {
                            s.schedule_distribution_save(w, cx);
                        }
                        cx.notify()
                    }
                },
            ));
        }
        let full = self.gallery.len() >= 32;
        let add = ctl(
            "dist-gallery",
            l.t("添加图库图片", "Add gallery images"),
            false,
            cx,
            move |s, w, cx| {
                if !full {
                    s.artwork_files(project, false, w, cx)
                }
            },
        )
        .flex_row_reverse()
        .child("+");
        let mut slides = Vec::new();
        for (i, slide) in self.gallery.iter().enumerate() {
            let mut controls = row().flex_none().child(
                muted(p, format!("{} · {}", i + 1, filename(&slide.image.path)))
                    .flex_1()
                    .truncate(),
            );
            for (j, delta) in [-1isize, 1].into_iter().enumerate() {
                let target = i.saturating_add_signed(delta);
                if target == i || target >= self.gallery.len() {
                    continue;
                }
                controls = controls.child(ctl(
                    ("dist-img-order", i * 2 + j),
                    if j == 0 { "↑" } else { "↓" },
                    false,
                    cx,
                    move |s, w, cx| {
                        if !s.shell.working {
                            active(s, project).gallery.swap(i, target);
                            if project {
                                s.schedule_distribution_save(w, cx);
                            }
                            cx.notify()
                        }
                    },
                ))
            }
            controls = controls.child(ctl(
                ("dist-img-delete", i),
                l.t("移除", "Remove"),
                false,
                cx,
                move |s, w, cx| {
                    if !s.shell.working {
                        active(s, project).gallery.remove(i);
                        if project {
                            s.schedule_distribution_save(w, cx);
                        }
                        cx.notify()
                    }
                },
            ));
            slides.push(
                stack().gap_1().flex_none().child(controls).child(
                    row().child(tile(&slide.image, p)).child(
                        stack()
                            .flex_1()
                            .gap_1()
                            .child(
                                row().child(muted(p, "ZH")).child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Input::new(&slide.zh).disabled(busy)),
                                ),
                            )
                            .child(
                                row().child(muted(p, "EN")).child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(Input::new(&slide.en).disabled(busy)),
                                ),
                            ),
                    ),
                ),
            )
        }
        Studio::presentation_layout(project, p, busy, avatar, upload, add, slides)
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
    fn artwork_files(
        &mut self,
        project: bool,
        avatar: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let owner = project.then(|| library(self).project.as_ref().unwrap().project.clone());
        let q = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: !avatar,
                prompt: Some(l.t("选择图片", "Select artwork").into()),
            },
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
