//! Picture-filter projects. Only the original and final image are uploaded.
//! The divider clips the two GPU images without resampling while dragging.
use super::*;
use forms::Form;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use image::{Frame, RgbaImage};
use serde_json::{Value, json};
use service::filters::{self, Collection};
const PARAMS: [(&str, &str, &str, f32, f32, f32, f32); 7] = [
    ("exposure", "曝光", "Exposure", -2., 2., 0.05, 0.),
    ("contrast", "对比度", "Contrast", 0., 2., 0.02, 1.),
    ("saturation", "饱和度", "Saturation", 0., 2., 0.02, 1.),
    ("temperature", "色温", "Temperature", -1., 1., 0.02, 0.),
    ("tint", "色调", "Tint", -1., 1., 0.02, 0.),
    ("gamma", "伽马", "Gamma", 0.5, 2., 0.02, 1.),
    ("strength", "强度", "Strength", 0., 1., 0.01, 1.),
];
fn defaults() -> Value {
    let mut v = json!({});
    for (key, _, _, _, _, _, default) in PARAMS {
        v[key] = json!(default)
    }
    v
}
fn render(mut image: RgbaImage) -> Arc<RenderImage> {
    for p in image.pixels_mut() {
        p.0.swap(0, 2)
    }
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}
fn error(e: impl ToString, l: Locale) -> CommandError {
    let key = e.to_string();
    let reason = match key.split(':').next().unwrap_or_default() {
        "filter_name_invalid" => l.t(
            "检查中英文名称，名称须为 1 到 80 个字符且不能包含特殊符号。",
            "Use 1–80 characters with no reserved symbols for both names.",
        ),
        "filter_project_changed" => l.t(
            "滤镜项目已被其他程序修改，请重新加载。",
            "Filter project changed externally. Reload to continue.",
        ),
        "filter_source_changed" | "filter_source_missing" => l.t(
            "来源文件缺失或已修改，请重新配置。",
            "A source changed or is missing. Reconfigure sources.",
        ),
        "filter_preview_invalid" | "filter_preview_missing" => {
            l.t("无法读取预览图片。", "Cannot load the preview image.")
        }
        _ => l.t("滤镜操作失败", "Filter operation failed"),
    };
    support::invalid(format!("{reason} · {key}"))
}
fn command(
    a: &Services,
    project: &str,
    action: &str,
    payload: Value,
    l: Locale,
) -> Result<Value, CommandError> {
    a.block_on(code_flow(
        &a.state,
        FlowRequest {
            project: project.into(),
            action: action.into(),
            payload,
        },
    ))
    .map_err(|e| error(e.message, l))
}

pub(super) struct Filters {
    project: String,
    pub collection: Option<Collection>,
    pub form: Form,
    paths: Value,
    revision: Value,
    configuring: bool,
    selected: usize,
    modified: bool,
    sliders: Vec<Entity<SliderState>>,
    split: Entity<SliderState>,
    original: Option<Arc<RenderImage>>,
    pub graded: Option<Arc<RenderImage>>,
    epoch: u64,
    pub running: bool,
}
fn active(s: &mut Studio) -> &mut Filters {
    s.shell.flow.filters.as_mut().unwrap()
}
fn custom(doc: &Value, i: usize) -> Option<&Value> {
    i.checked_sub(21).and_then(|i| doc["entries"].get(i))
}
fn names(doc: &Value, i: usize) -> &Value {
    if i < 21 {
        &doc["originalNames"][i]
    } else {
        &doc["entries"][i - 21]["names"]
    }
}
fn localized(name: &Value, l: Locale) -> String {
    name[l.t("zh", "en")]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}
fn replace_image(
    slot: &mut Option<Arc<RenderImage>>,
    image: Option<Arc<RenderImage>>,
    cx: &mut Context<Studio>,
) {
    if let Some(old) = std::mem::replace(slot, image) {
        cx.defer(move |cx| cx.drop_image(old, None))
    }
}
impl Filters {
    pub fn release(&mut self, cx: &mut Context<Studio>) {
        replace_image(&mut self.graded, None, cx);
        replace_image(&mut self.original, None, cx);
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.modified || self.form.changed(cx)
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        self.form.flush(cx, l)?;
        if !self.configuring
            && self.form.changed(cx)
            && let Some(collection) = &mut self.collection
        {
            let target = if self.selected < 21 {
                &mut collection.document["originalNames"][self.selected]
            } else {
                &mut collection.document["entries"][self.selected - 21]["names"]
            };
            *target = self.form.value.clone();
            self.form = Form::new(target.clone());
            self.modified = true;
        }
        Ok(())
    }
    fn set_controls(&mut self, cx: &mut Context<Studio>) {
        self.sliders.clear();
        if self.configuring {
            self.form = Form::new(self.paths.clone());
            return;
        }
        let Some(c) = &self.collection else { return };
        let doc = &c.document;
        self.form = Form::new(names(doc, self.selected).clone());
        if let Some(entry) = custom(doc, self.selected) {
            for (i, (key, _, _, min, max, step, default)) in PARAMS.into_iter().enumerate() {
                let value = entry["parameters"][key]
                    .as_f64()
                    .unwrap_or(f64::from(default)) as f32;
                let slider = cx.new(|_| {
                    SliderState::new()
                        .min(min)
                        .max(max)
                        .step(step)
                        .default_value(value)
                });
                cx.subscribe(
                    &slider,
                    move |s, entity, SliderEvent::Change(value): &SliderEvent, cx| {
                        if s.shell.working {
                            return;
                        }
                        if s.shell.flow.filters.as_ref().and_then(|d| d.sliders.get(i))
                            != Some(&entity)
                        {
                            return;
                        }
                        s.filter_adjust(i, value.start(), cx);
                    },
                )
                .detach();
                self.sliders.push(slider)
            }
        }
    }
}

impl Studio {
    pub(super) fn load_filters(&mut self, project: String, index: usize, cx: &mut Context<Self>) {
        let l = self.language;
        self.service(
            cx,
            move |a| {
                let discovery = command(a, &project, "filter-project-discover", json!({}), l)?;
                let (data, warning) = match filters::read(a, &project) {
                    Ok(v) => (v, None),
                    Err(e) => (None, Some(error_text(error(e, l)))),
                };
                let original = data.as_ref().map(|v| render((*v.image).clone()));
                Ok((project, discovery, data, original, warning))
            },
            move |s, (project, setup, collection, original, warning), cx| {
                let split = cx.new(|_| {
                    SliderState::new()
                        .min(0.)
                        .max(100.)
                        .step(1.)
                        .default_value(50.)
                });
                cx.subscribe(&split, |_, _, _: &SliderEvent, cx| cx.notify())
                    .detach();
                let selected = collection
                    .as_ref()
                    .filter(|v| index < 21 || custom(&v.document, index).is_some())
                    .map(|_| index)
                    .unwrap_or(1);
                let mut filters = Filters {
                    project,
                    configuring: collection.is_none(),
                    paths: setup["paths"].clone(),
                    revision: setup["documentRevision"].clone(),
                    collection,
                    form: Form::default(),
                    selected,
                    modified: false,
                    sliders: vec![],
                    split,
                    original,
                    graded: None,
                    epoch: 0,
                    running: false,
                };
                filters.set_controls(cx);
                if let Some(old) = &mut s.shell.flow.filters {
                    old.release(cx)
                }
                s.shell.flow.filters = Some(filters);
                s.failed = warning;
                s.refresh_filter(cx)
            },
        )
    }
    fn refresh_filter(&mut self, cx: &mut Context<Self>) {
        let d = active(self);
        d.epoch = d.epoch.wrapping_add(1);
        if d.running || d.configuring {
            return;
        }
        let Some(c) = &d.collection else { return };
        let entry = custom(&c.document, d.selected);
        let params = entry.map(|v| v["parameters"].clone());
        let base = entry
            .and_then(|v| v["base"].as_u64())
            .map(|i| i as usize)
            .unwrap_or(d.selected);
        if params.is_none() && base == 0 {
            replace_image(&mut d.graded, None, cx);
            cx.notify();
            return;
        }
        d.running = true;
        let (epoch, tables, source) = (d.epoch, c.source.clone(), c.image.clone());
        let owner = tables.clone();
        let task = cx
            .background_executor()
            .spawn(async move { tables.apply(base, params.as_ref(), &source).map(render) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let Some(d) = &mut s.shell.flow.filters else {
                    return;
                };
                if !d
                    .collection
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(&c.source, &owner))
                {
                    return;
                }
                d.running = false;
                if d.epoch != epoch {
                    return s.refresh_filter(cx);
                }
                match result {
                    Ok(output) => replace_image(&mut d.graded, Some(output), cx),
                    Err(e) => s.failed = Some(error_text(error(e, s.language))),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn save_filters(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = active(self);
        if let Err(e) = d.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        let (project, index) = (d.project.clone(), d.selected);
        if d.configuring {
            let mut payload = d.form.value.clone();
            payload["documentRevision"] = d.revision.clone();
            self.service(
                cx,
                move |a| {
                    command(a, &project, "filter-project-configure", payload, l)?;
                    Ok(project)
                },
                move |s, p, cx| s.load_filters(p, index, cx),
            );
        } else if let Some(c) = &d.collection {
            let payload = json!({"documentRevision":c.revision,"document":c.document});
            self.service(
                cx,
                move |a| command(a, &project, "filter-project-save", payload, l),
                |s, next, _| {
                    let d = active(s);
                    d.revision = next["documentRevision"].clone();
                    if let Some(c) = &mut d.collection {
                        c.revision = d.revision.as_str().unwrap_or_default().to_owned()
                    }
                    d.modified = false;
                    s.saved = true
                },
            );
        }
    }
    pub(super) fn filter_adjust(&mut self, i: usize, value: f32, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let d = active(self);
        let Some(c) = &mut d.collection else { return };
        if d.selected < 21 {
            return;
        }
        let (key, _, _, lo, hi, _, _) = PARAMS[i];
        let v = f64::from((value.clamp(lo, hi) * 100.).round()) / 100.;
        c.document["entries"][d.selected - 21]["parameters"][key] = json!(v);
        d.modified = true;
        self.saved = false;
        self.refresh_filter(cx);
        cx.notify()
    }
    pub(super) fn filter_command(&mut self, action: Operation, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = active(self);
        if let Err(e) = d.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        if matches!(action, Operation::Paths) {
            if d.modified {
                self.failed = Some(
                    l.t("请先保存滤镜修改。", "Save your filter edits first.")
                        .into(),
                );
                cx.notify();
                return;
            }
            if d.collection.is_some() {
                d.configuring = !d.configuring
            }
        } else if let Some(c) = &mut d.collection {
            let doc = &mut c.document;
            let entries = doc["entries"].as_array_mut().unwrap();
            match action {
                Operation::Select(i) if i < 21 + entries.len() => d.selected = i,
                Operation::Add if entries.len() < 64 => {
                    d.selected = 21 + entries.len();
                    entries.push(json!({"id":uuid::Uuid::new_v4().to_string(),"base":1,"names":{"zh":"新滤镜","en":"New filter"},"parameters":defaults()}));
                    d.modified = true
                }
                Operation::Delete if d.selected >= 21 => {
                    entries.remove(d.selected - 21);
                    d.selected = if entries.is_empty() { 1 } else { 21 };
                    d.modified = true
                }
                Operation::Base(i) if i < 18 && d.selected >= 21 => {
                    entries[d.selected - 21]["base"] = json!(i);
                    d.modified = true
                }
                Operation::Reset if d.selected >= 21 => {
                    entries[d.selected - 21]["parameters"] = defaults();
                    d.modified = true
                }
                Operation::Restore if d.selected < 21 => {
                    doc["originalNames"][d.selected] = doc["source"]["names"][d.selected].clone();
                    d.modified = true
                }
                Operation::Calibration => {
                    c.document["preview"] = Value::Null;
                    let img = filters::calibration();
                    replace_image(&mut d.original, Some(render(img.clone())), cx);
                    c.image = Arc::new(img);
                    d.modified = true
                }
                _ => return,
            }
        }
        d.set_controls(cx);
        self.failed = None;
        self.saved = false;
        self.refresh_filter(cx);
        cx.notify()
    }
    pub(super) fn filter_image(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let l = self.language;
        let project = active(self).project.clone();
        self.service(
            cx,
            move |a| {
                let saved = command(
                    a,
                    &project,
                    "filter-preview-import",
                    json!({"path":path}),
                    l,
                )?;
                let relative = saved["path"].as_str().unwrap_or_default();
                let frame = filters::frame(a, &project, relative).map_err(|e| error(e, l))?;
                Ok((relative.to_owned(), render(frame.clone()), Arc::new(frame)))
            },
            |s, (path, original, image), cx| {
                let d = active(s);
                if let Some(c) = &mut d.collection {
                    c.document["preview"] = json!(path);
                    c.image = image;
                    replace_image(&mut d.original, Some(original), cx);
                    d.modified = true;
                    s.refresh_filter(cx)
                }
            },
        )
    }
}
#[derive(Clone, Copy)]
pub(super) enum Operation {
    Select(usize),
    Base(usize),
    Add,
    Delete,
    Reset,
    Restore,
    Calibration,
    Paths,
}

impl Studio {
    fn pick_filter(&mut self, kind: Option<&'static str>, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let folder = kind == Some("folder");
        let project = active(self).project.clone();
        let q = cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(
                if folder {
                    l.t("选择 SimCityData 目录", "Choose SimCityData folder")
                } else {
                    l.t("选择文件", "Choose file")
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut files))) = q.await
                && let Some(path) = files.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    if s.shell.working
                        || !s
                            .shell
                            .flow
                            .filters
                            .as_ref()
                            .is_some_and(|d| d.project == project)
                    {
                        return;
                    }
                    match kind {
                        None => s.filter_image(path, cx),
                        Some("folder") => s.service(
                            cx,
                            move |a| {
                                command(
                                    a,
                                    &project,
                                    "filter-project-discover",
                                    json!({"directory":path}),
                                    l,
                                )
                            },
                            |s, setup, _| {
                                let d = active(s);
                                d.form = Form::new(setup["paths"].clone());
                                d.form.touch();
                            },
                        ),
                        Some(key) => {
                            let d = active(s);
                            if d.form.flush(cx, l).is_ok() {
                                d.form.replace(&format!("/{key}"), json!(path));
                                cx.notify()
                            }
                        }
                    }
                });
            }
        })
        .detach()
    }
    pub(super) fn filter_view(&self, p: Palette, cx: &Context<Self>, mut top: Div) -> Div {
        use Operation::*;
        let l = p.language;
        let d = self.shell.flow.filters.as_ref().unwrap();
        let busy = self.shell.working;
        top = top
            .child(ctl(
                "reload-filters",
                l.t("重新加载", "Reload"),
                false,
                cx,
                |s, w, cx| s.discard_flow(w, cx),
            ))
            .when(d.collection.is_some(), |v| {
                v.child(ctl(
                    "source-paths",
                    if d.configuring {
                        l.t("返回", "Back")
                    } else {
                        l.t("配置来源", "Configure sources")
                    },
                    false,
                    cx,
                    |s, _, cx| s.filter_command(Paths, cx),
                ))
            })
            .when(d.configuring || d.changed(cx), |v| {
                v.child(ctl(
                    "save-filters",
                    if d.configuring {
                        l.t("读取并保存来源", "Capture sources")
                    } else {
                        l.t("保存滤镜", "Save filters")
                    },
                    true,
                    cx,
                    |s, _, cx| s.save_filters(cx),
                ))
            });
        let out = stack().min_h_0().flex_1().gap_2().child(top);
        if d.configuring {
            let mut buttons = row().flex_wrap();
            for key in ["folder", "appPath", "menuPath", "zhPath", "enPath"] {
                buttons = buttons.child(ctl(
                    key,
                    match key {
                        "folder" => l.t("自动识别目录", "Scan directory"),
                        "appPath" => l.t("应用资源包", "Application package"),
                        "menuPath" => l.t("菜单资源包", "Menu package"),
                        "zhPath" => l.t("中文语言包", "Chinese locale"),
                        _ => l.t("英文语言包", "English locale"),
                    },
                    false,
                    cx,
                    move |s, _, cx| s.pick_filter(Some(key), cx),
                ))
            }
            return out.child(panel(p).flex_1().child(heading(l.t("滤镜来源","Filter sources"))).child(muted(p,l.t("选择 SimCityData 自动识别资源，或单独指定文件。更新来源时保留已有滤镜与自定义名称。","Scan SimCityData or select each source. Reconfiguration preserves custom filters and names."))).child(buttons)
          .child(d.form.show(p,cx,|s|&mut active(s).form,busy)));
        }
        let Some(c) = &d.collection else { return out };
        let doc = &c.document;
        let entries = doc["entries"].as_array().unwrap();
        let entry = custom(doc, d.selected);
        let mut library = scroll("filter-list");
        for (title, begin, count) in [
            (l.t("自定义", "Custom"), 21, entries.len()),
            (l.t("原版", "Originals"), 0, 21),
        ] {
            if count == 0 {
                continue;
            }
            library = library.child(heading(title).my_1());
            for i in begin..begin + count {
                let name = if i == d.selected {
                    &d.form.value
                } else {
                    names(doc, i)
                };
                library = library.child(
                    item(("filter", i), i == d.selected, cx, move |s, _, cx| {
                        s.filter_command(Select(i), cx)
                    })
                    .child(muted(p, format!("{:02}", i)))
                    .child(div().truncate().child(localized(name, l))),
                )
            }
        }
        let left = panel(p)
            .w(px(202.))
            .flex_none()
            .when(entries.len() < 64, |v| {
                v.child(ctl(
                    "add-filter",
                    l.t("新建滤镜", "New filter"),
                    true,
                    cx,
                    |s, _, cx| s.filter_command(Add, cx),
                ))
            })
            .child(library);
        let mut center = panel(p).min_w_0().flex_1().child(
            row()
                .flex_wrap()
                .child(ctl(
                    "open-preview",
                    l.t("导入预览图片", "Import preview"),
                    false,
                    cx,
                    |s, _, cx| s.pick_filter(None, cx),
                ))
                .child(ctl(
                    "calibration",
                    l.t("校色图", "Test chart"),
                    false,
                    cx,
                    |s, _, cx| s.filter_command(Calibration, cx),
                ))
                .when(d.running, |v| {
                    v.child(muted(p, l.t("正在预览…", "Rendering…")))
                }),
        );
        let split = d.split.read(cx).value().start() * 0.01;
        let mut frame = div()
            .relative()
            .bg(rgb(p.bg))
            .flex_1()
            .min_h_0()
            .overflow_hidden();
        if let Some(image) = d.graded.as_ref().or(d.original.as_ref()) {
            frame = frame.child(
                img(image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
        }
        if let Some(original) = &d.original
            && split > 0.
        {
            frame = frame.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative(split))
                    .overflow_hidden()
                    .child(
                        img(original.clone())
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(relative(1. / split))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .h_full()
                            .w(px(2.))
                            .bg(rgb(p.primary)),
                    ),
            )
        }
        center = center.child(frame).child(
            row()
                .child(muted(p, l.t("原图", "Before")))
                .child(div().flex_1().child(Slider::new(&d.split)))
                .child(muted(p, l.t("效果", "After"))),
        );
        let mut right = panel(p)
            .w(px(284.))
            .flex_none()
            .min_h_0()
            .child(heading(l.t("菜单名称", "Menu names")))
            .child(
                stack()
                    .h(px(if d.form.editing() { 245. } else { 98. }))
                    .flex_none()
                    .child(d.form.show(p, cx, |s| &mut active(s).form, busy)),
            );
        if let Some(entry) = entry {
            let base = entry["base"].as_u64().unwrap_or(0) as usize;
            let mut controls = scroll("filter-adjust").gap_2().child(
                row()
                    .justify_between()
                    .child(ctl("prev-base", "‹", false, cx, move |s, _, cx| {
                        s.filter_command(Base((base + 17) % 18), cx)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(localized(names(doc, base), l)),
                    )
                    .child(ctl("next-base", "›", false, cx, move |s, _, cx| {
                        s.filter_command(Base((base + 1) % 18), cx)
                    })),
            );
            for (i, slider) in d.sliders.iter().enumerate() {
                let (key, zh, en, ..) = PARAMS[i];
                controls = controls.child(
                    stack()
                        .gap_1()
                        .flex_none()
                        .child(
                            row()
                                .justify_between()
                                .child(div().child(l.t(zh, en)))
                                .child(muted(
                                    p,
                                    format!(
                                        "{:.2}",
                                        entry["parameters"][key].as_f64().unwrap_or_default()
                                    ),
                                )),
                        )
                        .child(Slider::new(slider).disabled(busy)),
                )
            }
            right = right.child(controls).child(
                row()
                    .flex_wrap()
                    .child(ctl(
                        "reset",
                        l.t("重置参数", "Reset"),
                        false,
                        cx,
                        |s, _, cx| s.filter_command(Reset, cx),
                    ))
                    .child(ctl(
                        "delete",
                        l.t("移除滤镜", "Remove filter"),
                        false,
                        cx,
                        |s, _, cx| s.filter_command(Delete, cx),
                    )),
            )
        } else {
            right = right.child(ctl(
                "restore",
                l.t("恢复原名", "Restore name"),
                false,
                cx,
                |s, _, cx| s.filter_command(Restore, cx),
            ))
        }
        out.child(
            div()
                .flex()
                .min_h_0()
                .flex_1()
                .gap_2()
                .child(left)
                .child(center)
                .child(right),
        )
    }
}
