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
        let mut panel = stack().gap_2().flex_none().child(
            row()
                .flex_wrap()
                .child(heading(l.t("展示图片", "Artwork")))
                .child(ctl(
                    "dist-avatar",
                    l.t("上传头像", "Choose avatar"),
                    false,
                    cx,
                    move |s, w, cx| s.artwork_files(project, true, w, cx),
                ))
                .child(ctl(
                    "dist-gallery",
                    l.t("添加画廊图片", "Add to gallery"),
                    false,
                    cx,
                    move |s, w, cx| s.artwork_files(project, false, w, cx),
                )),
        );
        if let Some(avatar) = &self.avatar {
            panel = panel.child(
                row()
                    .child(tile(avatar, p))
                    .child(
                        muted(p, filename(&avatar.path).to_owned())
                            .flex_1()
                            .truncate(),
                    )
                    .child(ctl(
                        "dist-no-avatar",
                        l.t("移除", "Remove"),
                        false,
                        cx,
                        move |s, _, cx| {
                            if !s.shell.working {
                                active(s, project).avatar = None;
                                cx.notify()
                            }
                        },
                    )),
            )
        }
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
                    move |s, _, cx| {
                        if !s.shell.working {
                            active(s, project).gallery.swap(i, target);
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
                move |s, _, cx| {
                    if !s.shell.working {
                        active(s, project).gallery.remove(i);
                        cx.notify()
                    }
                },
            ));
            panel = panel.child(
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
        panel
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
        let q = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: !avatar,
            prompt: Some(l.t("选择图片", "Select artwork").into()),
        });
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
                                    art.gallery.push(Slide::new(item, w, cx))
                                }
                            }
                        },
                    );
                });
            }
        })
        .detach()
    }
}
