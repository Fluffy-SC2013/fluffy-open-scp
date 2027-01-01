//! Picture-filter projects. Only the original and final image are uploaded.
//! The divider clips the two GPU images without resampling while dragging.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use forms::Form;
use image::{Frame, RgbaImage};
use serde_json::{Value, json};
use service::filters::{self, Collection};
const PARAMS: [(&str, &str, &str, f32, f32, f32, f32); 7] = [
    ("exposure", "曝光", "Exposure", -2., 2., 0.05, 0.),
    ("contrast", "对比度", "Contrast", 0., 2., 0.02, 1.),
    ("saturation", "饱和度", "Saturation", 0., 2., 0.02, 1.),
    ("temperature", "色温", "Temperature", -1., 1., 0.02, 0.),
    ("tint", "色调", "Tint", -1., 1., 0.02, 0.),
    ("gamma", "中间调", "Gamma", 0.5, 2., 0.02, 1.),
    ("strength", "滤镜强度", "Filter strength", 0., 1., 0.01, 1.),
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

#[derive(Default)]
struct Inputs {
    directory: Option<Entity<InputState>>,
    fields: Vec<Entity<InputState>>,
    numbers: Vec<Entity<InputState>>,
    sync: Option<usize>,
    slider_sync: Option<(usize, f32)>,
}
const PATHS: [&str; 4] = ["appPath", "menuPath", "enPath", "zhPath"];
const NAMES: [&str; 2] = ["zh", "en"];
pub(super) struct Filters {
    inputs: Inputs,
    focus: FocusHandle,
    directory: String,
    project: String,
    pub collection: Option<Collection>,
    pub form: Form,
    paths: Value,
    revision: Value,
    configuring: bool,
    open_settings: bool,
    selected: usize,
    modified: bool,
    sliders: Vec<Entity<SliderState>>,
    split: Entity<SliderState>,
    frame_ratio: f32,
    frame_height: f32,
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
        crate::ui::frame_retirement::retire(cx, old)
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
        self.inputs = Inputs::default();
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
        self.read_service(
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
                let index = if index == 1
                    && collection
                        .as_ref()
                        .is_some_and(|c| custom(&c.document, 21).is_some())
                {
                    21
                } else {
                    index
                };
                let selected = collection
                    .as_ref()
                    .filter(|v| index < 21 || custom(&v.document, index).is_some())
                    .map(|_| index)
                    .unwrap_or(1);
                let mut filters = Filters {
                    inputs: Inputs::default(),
                    focus: cx.focus_handle(),
                    directory: setup["directory"].as_str().unwrap_or_default().into(),
                    project,
                    configuring: collection.is_none(),
                    open_settings: false,
                    paths: setup["paths"].clone(),
                    revision: setup["documentRevision"].clone(),
                    collection,
                    form: Form::default(),
                    selected,
                    modified: false,
                    sliders: vec![],
                    split,
                    frame_ratio: 1.,
                    frame_height: 1.,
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
        self.save_filters_then(false, cx)
    }
    fn save_filters_then(&mut self, paths: bool, cx: &mut Context<Self>) {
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
                move |s, next, cx| {
                    let d = active(s);
                    d.revision = next["documentRevision"].clone();
                    if let Some(c) = &mut d.collection {
                        c.revision = d.revision.as_str().unwrap_or_default().to_owned()
                    }
                    d.modified = false;
                    if paths {
                        d.configuring = true;
                        d.set_controls(cx);
                    }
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
        d.inputs.sync = Some(i);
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
                self.save_filters_then(true, cx);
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
                Operation::Delete(i) if i >= 21 && i - 21 < entries.len() => {
                    entries.remove(i - 21);
                    if i == d.selected {
                        d.selected = if entries.is_empty() { 1 } else { 21 };
                    } else if i < d.selected {
                        d.selected -= 1;
                    }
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
    Delete(usize),
    Reset,
    Restore,
    Calibration,
    Paths,
}

impl Studio {
    fn discover_filter_directory(&mut self, path: String, cx: &mut Context<Self>) {
        if self.shell.working || path.trim().is_empty() {
            return;
        }
        let l = self.language;
        let project = active(self).project.clone();
        self.read_service(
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
                d.directory = setup["directory"].as_str().unwrap_or_default().into();
                d.inputs = Inputs::default();
                d.form = Form::new(setup["paths"].clone());
                d.form.touch();
            },
        )
    }
    pub(super) fn open_filter_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let d = active(self);
        if d.changed(cx) {
            d.open_settings = true;
            self.save_filters(cx);
        } else {
            self.show_tab(workbench::repo::Tab::Settings, w, cx);
        }
    }
    pub(super) fn mount_filter_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working || self.shell.services.is_none() {
            return;
        }
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .filter(|pr| pr.folder_exists)
            .map(|pr| pr.rel_path.clone())
        else {
            return;
        };
        let Some(d) = self
            .shell
            .flow
            .filters
            .as_mut()
            .filter(|d| d.project == project)
        else {
            if self.failed.is_none() {
                self.load_filters(project, 1, cx);
            }
            return;
        };
        if !d.configuring && !d.changed(cx) {
            d.configuring = true;
            d.set_controls(cx);
            self.mount_filters(w, cx);
        }
    }
    pub(super) fn filter_settings_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        if let Some(d) = self.shell.flow.filters.as_ref()
            && self
                .shell
                .project
                .selected
                .as_ref()
                .is_some_and(|pr| pr.rel_path == d.project)
        {
            if d.configuring {
                return self.filter_sources_card(p, cx, false);
            }
            if d.changed(cx) {
                return panel(p)
                    .child(muted(
                        p,
                        p.language.t(
                            "请先保存或放弃当前编辑。",
                            "Save or discard the current edits first.",
                        ),
                    ))
                    .child(ctl(
                        "filter-edit-save",
                        p.language.t("保存", "Save"),
                        true,
                        cx,
                        |s, _, cx| s.save_filters(cx),
                    ));
            }
        }
        muted(
            p,
            p.language
                .t("正在识别游戏资源…", "Detecting game resources…"),
        )
    }
    fn filter_sources_card(&self, p: Palette, cx: &Context<Self>, initial: bool) -> Div {
        let l = p.language;
        let busy = self.shell.working;
        let d = self.shell.flow.filters.as_ref().unwrap();
        let complete = d.form.value["appPath"]
            .as_str()
            .is_some_and(|path| !path.trim().is_empty());
        let hint = if initial {
            l.t("已配置的SimCityData 文件夹会自动识别资源，确认后开始开发。","Resources are detected in the configured SimCityData folder. Confirm to start editing.")
        } else {
            l.t(
                "修改源资源配置时，保留已有滤镜、参数和菜单词条。",
                "Changing source packages preserves existing filters, settings and menu entries.",
            )
        };
        let mut fields = panel(p)
            .w_full()
            .flex_none()
            .gap_3()
            .p_4()
            .when(initial, |v| v.max_w(px(760.)))
            .child(
                row()
                    .gap_2()
                    .pb_3()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        gpui_component::Icon::default()
                            .path("lucide/FolderOpen.svg")
                            .size(px(18.))
                            .text_color(rgb(p.primary)),
                    )
                    .child(
                        stack()
                            .gap_1()
                            .child(heading(l.t("滤镜项目配置", "Filter project configuration")))
                            .child(muted(p, hint)),
                    ),
            );
        let source_row = |key: &'static str, name: &'static str, input: &Entity<InputState>| {
            row()
                .flex_none()
                .gap_2()
                .child(div().w(px(160.)).flex_none().child(name))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(input).disabled(busy)),
                )
                .child(ctl(
                    key,
                    l.t("浏览", "Browse"),
                    false,
                    cx,
                    move |s, _, cx| s.pick_filter(Some(key), cx),
                ))
        };
        if let Some(input) = &d.inputs.directory {
            let path = val(input, cx);
            let disabled = busy || path.trim().is_empty();
            fields=fields.child(source_row("folder",l.t("SimCityData 文件夹","SimCityData folder"),input))
            .child(row().child(muted(p,if busy{l.t("正在识别游戏资源…","Detecting game resources…")}
                else if complete {l.t("源包已就绪。语言包可选，缺失词条使用内置名称。","Source package ready. Locale packages are optional. Missing entries use built-in names.")}
                else {l.t("请选择SimCityData 文件夹，或补齐下方文件。","Select the SimCityData folder or provide the files below.")}).flex_1())
            .child(ctl("filter-discover",l.t("重新检测","Detect again"),false,cx,move |s,_,cx|s.discover_filter_directory(path.clone(),cx))
                .when(disabled,|v|v.opacity(0.5))));
        }
        for (i, (&key, input)) in PATHS.iter().zip(&d.inputs.fields).enumerate() {
            let name = match i {
                0 => "SimCity_App.package",
                1 => l.t("菜单覆盖包（可选）", "Menu overlay (optional)"),
                2 => l.t("英文语言包（可选）", "English locale (optional)"),
                _ => l.t("中文语言包（可选）", "Chinese locale (optional)"),
            };
            fields = fields.child(source_row(key, name, input));
        }
        fields.child(
            row()
                .pt_3()
                .border_t_1()
                .border_color(rgb(p.line))
                .child(
                    muted(
                        p,
                        l.t(
                            "配置保存到本项目，游戏源文件保持不变。",
                            "Configuration is saved to this project. Game files stay unchanged.",
                        ),
                    )
                    .flex_1(),
                )
                .child(
                    ctl(
                        "save-filters",
                        if initial {
                            l.t("开始开发", "Start editing")
                        } else {
                            l.t("保存源配置", "Save source configuration")
                        },
                        true,
                        cx,
                        move |s, _, cx| {
                            if complete {
                                s.save_filters(cx)
                            }
                        },
                    )
                    .when(!complete || busy, |v| v.opacity(0.5))
                    .debug_selector(|| "studio-filter-save".into()),
                ),
        )
    }
    pub(super) fn mount_filters(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.shell.working
            && let Some(d) = self.shell.flow.filters.as_mut()
            && std::mem::take(&mut d.open_settings)
            && self.shell.page == Page::Develop
            && self.failed.is_none()
            && !d.changed(cx)
        {
            self.show_tab(workbench::repo::Tab::Settings, w, cx);
        }
        let Some(d) = self.shell.flow.filters.as_mut() else {
            return;
        };
        if d.configuring && d.inputs.directory.is_none() {
            let input = field(w, cx, d.directory.clone());
            cx.subscribe(&input, |_, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify()
            })
            .detach();
            d.inputs.directory = Some(input);
        }
        if d.inputs.fields.is_empty() {
            let keys: &[&str] = if d.configuring { &PATHS } else { &NAMES };
            for (i, &key) in keys.iter().enumerate() {
                let input = field(
                    w,
                    cx,
                    d.form.value[key].as_str().unwrap_or_default().to_owned(),
                );
                cx.subscribe(
                    &input,
                    move |s, entity, event: &gpui_component::input::InputEvent, cx| {
                        if !matches!(event, gpui_component::input::InputEvent::Change)
                            || s.shell.working
                        {
                            return;
                        }
                        let Some(d) = &mut s.shell.flow.filters else {
                            return;
                        };
                        if d.inputs.fields.get(i) != Some(&entity) {
                            return;
                        }
                        d.form.replace(&format!("/{key}"), json!(val(&entity, cx)));
                        s.saved = false;
                        cx.notify();
                    },
                )
                .detach();
                d.inputs.fields.push(input);
            }
        }
        let Some(entry) = d
            .collection
            .as_ref()
            .and_then(|c| custom(&c.document, d.selected))
        else {
            return;
        };
        if d.configuring {
            return;
        }
        if let Some(i) = d.inputs.sync.take()
            && let Some(input) = d.inputs.numbers.get(i)
        {
            let text = entry["parameters"][PARAMS[i].0]
                .as_f64()
                .unwrap_or_default()
                .to_string();
            if val(input, cx) != text {
                input.update(cx, |v, cx| v.set_value(text, w, cx));
            }
        }
        if let Some((i, number)) = d.inputs.slider_sync.take()
            && let Some(slider) = d.sliders.get(i)
        {
            slider.update(cx, |v, cx| v.set_value(number, w, cx));
        }
        if !d.inputs.numbers.is_empty() {
            return;
        }
        for (i, (key, _, _, lo, hi, _, _)) in PARAMS.into_iter().enumerate() {
            let initial = entry["parameters"][key].as_f64().unwrap_or_default();
            let input = field(w, cx, initial.to_string());
            cx.subscribe(
                &input,
                move |s, entity, event: &gpui_component::input::InputEvent, cx| {
                    if s.shell.working {
                        return;
                    }
                    let Some(d) = &mut s.shell.flow.filters else {
                        return;
                    };
                    if d.inputs.numbers.get(i) != Some(&entity) {
                        return;
                    }
                    match event {
                        gpui_component::input::InputEvent::Blur
                        | gpui_component::input::InputEvent::PressEnter { .. } => {
                            d.inputs.sync = Some(i);
                            cx.notify();
                            return;
                        }
                        gpui_component::input::InputEvent::Change => (),
                        _ => return,
                    }
                    let Ok(raw) = val(&entity, cx).trim().parse::<f32>() else {
                        return;
                    };
                    if !raw.is_finite() {
                        return;
                    }
                    let number = (raw.clamp(lo, hi) * 100.).round() / 100.;
                    let Some(c) = &mut d.collection else {
                        return;
                    };
                    let field = &mut c.document["entries"][d.selected - 21]["parameters"][key];
                    if field.as_f64().map(|v| v as f32) == Some(number) {
                        return;
                    }
                    *field = json!(number.to_string().parse::<f64>().unwrap());
                    d.modified = true;
                    d.inputs.slider_sync = Some((i, number));
                    s.saved = false;
                    s.refresh_filter(cx);
                    cx.notify();
                },
            )
            .detach();
            d.inputs.numbers.push(input);
        }
    }
    fn pick_filter(&mut self, kind: Option<&'static str>, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let folder = kind == Some("folder");
        let project = active(self).project.clone();
        let q = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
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
            },
        );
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
                        Some("folder") => {
                            s.discover_filter_directory(path.to_string_lossy().into_owned(), cx)
                        }
                        Some(key) => {
                            let d = active(s);
                            if d.form.flush(cx, l).is_ok() {
                                d.form.replace(&format!("/{key}"), json!(path));
                                d.inputs = Inputs::default();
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
        if d.configuring {
            return stack().flex_1().min_h_0().child(top).child(
                scroll("filter-paths")
                    .p_3()
                    .items_center()
                    .child(self.filter_sources_card(p, cx, true)),
            );
        }
        let dirty = d.changed(cx);
        let disabled = busy || !dirty;
        top = top
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(heading(l.t("画面滤镜", "Picture filters")))
            .child(
                muted(
                    p,
                    if dirty {
                        l.t("未保存", "Unsaved")
                    } else {
                        l.t("已保存", "Saved")
                    },
                )
                .flex_1(),
            )
            .child(
                ctl(
                    "source-paths",
                    l.t("项目配置", "Project settings"),
                    false,
                    cx,
                    |s, w, cx| s.open_filter_settings(w, cx),
                )
                .debug_selector(|| "studio-filter-settings".into()),
            )
            .child(ctl(
                "open-preview",
                l.t("载入截图", "Load screenshot"),
                false,
                cx,
                |s, _, cx| s.pick_filter(None, cx),
            ).image_drop(ImageSlot::Image, cx, |s, files, _, cx| s.filter_image(files[0].clone(), cx)))
            .child(
                ctl(
                    "save-filters",
                    l.t("保存", "Save"),
                    true,
                    cx,
                    move |s, _, cx| {
                        if !disabled {
                            s.save_filters(cx)
                        }
                    },
                )
                .when(disabled, |v| v.opacity(0.5))
                .debug_selector(|| "studio-filter-save".into()),
            );
        let out = stack().min_h_0().flex_1().child(top);
        let Some(c) = &d.collection else { return out };
        let doc = &c.document;
        let entries = doc["entries"].as_array().unwrap();
        let entry = custom(doc, d.selected);
        let out = out.child(
            row()
                .px_3()
                .py_1()
                .flex_none()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(muted(p, l.t("菜单源包", "Menu source")))
                .child(
                    muted(
                        p,
                        doc["source"]["menuSource"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                    )
                    .font_family("Consolas")
                    .min_w_0()
                    .flex_1()
                    .truncate(),
                )
                .child(muted(
                    p,
                    format!(
                        "{} {}",
                        entries.len(),
                        l.t("个自定义滤镜", "custom filters")
                    ),
                )),
        );
        let mut library = scroll("filter-list").gap_0();
        for (title, begin, count) in [
            (l.t("自定义滤镜", "Custom filters"), 21, entries.len()),
            (l.t("原版菜单词条", "Original menu entries"), 0, 21),
        ] {
            library = library.child(
                row()
                    .flex_none()
                    .my_2()
                    .when(begin == 0, |v| v.mt_5())
                    .child(muted(p, title).flex_1())
                    .when(begin == 21, |v| {
                        v.child(
                            ctl("add-filter", l.t("添加", "Add"), false, cx, |s, _, cx| {
                                s.filter_command(Add, cx)
                            })
                            .when(entries.len() >= 64, |v| v.opacity(0.5))
                            .debug_selector(|| "studio-filter-add".into()),
                        )
                    }),
            );
            for i in begin..begin + count {
                let name = if i == d.selected {
                    &d.form.value
                } else {
                    names(doc, i)
                };
                library = library.child(
                    row()
                        .flex_none()
                        .gap_0()
                        .child(
                            item(("filter", i), i == d.selected, cx, move |s, _, cx| {
                                s.filter_command(Select(i), cx)
                            })
                            .flex_1()
                            .min_w_0()
                            .h(px(28.))
                            .child(muted(p, i.to_string()).w(px(22.)).font_family("Consolas"))
                            .child(div().min_w_0().truncate().child(localized(name, l))),
                        )
                        .when(i >= 21, |v| {
                            v.child(
                                div()
                                    .id(("remove-filter", i))
                                    .flex_none()
                                    .px_2()
                                    .cursor_pointer().map(crate::ui::pressable)
                                    .hover(move |v| v.text_color(rgb(p.danger)))
                                    .child("×")
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.filter_command(Delete(i), cx)
                                    })),
                            )
                        }),
                );
            }
        }
        let left = stack()
            .w(px(180.))
            .px_2()
            .flex_none()
            .border_r_1()
            .border_color(rgb(p.line))
            .child(library);
        let mut center = stack().flex_1().p_3().gap_2().child(
            row()
                .justify_between()
                .child(muted(p, l.t("原图", "Original")))
                .child(muted(p, l.t("滤镜预览", "Filter preview"))),
        );
        let split = 0.5 + (d.split.read(cx).value().start() * 0.01 - 0.5) * d.frame_ratio;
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
                    ),
            )
        }
        frame = frame.child(
            div()
                .absolute()
                .left(relative(split))
                .top(relative((1. - d.frame_height) * 0.5))
                .h(relative(d.frame_height))
                .w(px(2.))
                .bg(rgb(p.primary))
                .child(
                    div()
                        .absolute()
                        .top(relative(0.5))
                        .mt(px(-14.))
                        .left(px(-13.))
                        .size(px(28.))
                        .rounded(px(3.))
                        .bg(rgb(p.surface))
                        .border_1()
                        .border_color(rgb(p.primary))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child("‹ ›"),
                ),
        );
        let area = std::rc::Rc::new(std::cell::Cell::new((0., 1.)));
        let ratio = c.image.width() as f32 / c.image.height().max(1) as f32;
        let rect = area.clone();
        let last_ratio = d.frame_ratio;
        let last_height = d.frame_height;
        let owner = cx.weak_entity();
        let mouse = move |s: &mut Studio, x: Pixels, w: &mut Window, cx: &mut Context<Studio>| {
            let d = active(s);
            let (left, width) = area.get();
            let value = ((f32::from(x) - left) * 100. / width).clamp(0., 100.);
            d.split.update(cx, |v, cx| v.set_value(value, w, cx));
            cx.notify()
        };
        let down = mouse.clone();
        let frame = frame
            .id("filter-compare")
            .track_focus(&d.focus)
            .cursor(CursorStyle::ResizeLeftRight)
            .debug_selector(|| "filter-compare".into())
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, _, _, cx| {
                        let available = f32::from(b.size.width).max(1.);
                        let width = available.min(f32::from(b.size.height) * ratio).max(1.);
                        rect.set((f32::from(b.origin.x) + (available - width) * 0.5, width));
                        let fraction = width / available;
                        let height = (width / ratio / f32::from(b.size.height).max(1.)).min(1.);
                        if (last_ratio - fraction).abs() > 0.0001
                            || (last_height - height).abs() > 0.0001
                        {
                            cx.defer(move |cx| {
                                let _ = owner.update(cx, |s, cx| {
                                    if let Some(d) = &mut s.shell.flow.filters {
                                        d.frame_ratio = fraction;
                                        d.frame_height = height;
                                        cx.notify();
                                    }
                                });
                            })
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    w.focus(&active(s).focus);
                    down(s, e.position.x, w, cx)
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    mouse(s, e.position.x, w, cx)
                }
            }))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let d = active(s);
                let step = if e.keystroke.modifiers.shift { 10. } else { 1. };
                let old = d.split.read(cx).value().start();
                let next = match e.keystroke.key.as_str() {
                    "left" => old - step,
                    "right" => old + step,
                    "home" => 0.,
                    "end" => 100.,
                    _ => return,
                };
                d.split
                    .update(cx, |v, cx| v.set_value(next.clamp(0., 100.), w, cx));
                cx.stop_propagation();
                cx.notify()
            }));
        let frame = frame.image_drop(ImageSlot::Image, cx, |s, files, _, cx| {
            s.filter_image(files[0].clone(), cx)
        });
        center=center.child(frame).child(row().flex_none()
            .child(muted(p,if doc["preview"].is_null(){l.t("当前显示色卡。载入一张关闭滤镜的游戏截图，可直接比较调色效果。","Showing a test chart. Load an unfiltered screenshot to compare colors.")}else{l.t("拖动分隔线，对比原图与滤镜效果。","Drag the divider to compare the original and filtered image.")}).flex_1())
            .when(!doc["preview"].is_null(),|v|v.child(ctl("calibration",l.t("色卡","Test chart"),false,cx,|s,_,cx|s.filter_command(Calibration,cx)))));
        let mut right = stack()
            .p_3()
            .border_l_1()
            .border_color(rgb(p.line))
            .w(px(300.))
            .flex_none()
            .min_h_0()
            .gap_2()
            .child(heading(l.t("菜单词条", "Menu entry")));
        for (name, field) in [l.t("中文名称", "Chinese"), l.t("英文名称", "English")]
            .into_iter()
            .zip(&d.inputs.fields)
        {
            right = right.child(
                row().flex_none().child(div().w(px(92.)).child(name)).child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(field).disabled(busy)),
                ),
            );
        }
        if let Some(entry) = entry {
            let base = entry["base"].as_u64().unwrap_or(0) as usize;
            let picker = studio_tools::scope::menu(
                "filter-base",
                (0..18).map(|i| localized(names(doc, i), l)).collect(),
                Some(base),
                l.t("基底滤镜", "Base filter"),
                cx,
                |s, i, _, cx| {
                    if s.shell.flow.filters.is_some() {
                        s.filter_command(Base(i), cx);
                    }
                },
            );
            let mut controls = scroll("filter-adjust")
                .gap_3()
                .child(heading(l.t("颜色参数", "Color parameters")).mt_3())
                .child(
                    row()
                        .flex_wrap()
                        .child(div().w(px(92.)).child(l.t("基底滤镜", "Base filter")))
                        .child(
                            div()
                                .h(px(28.))
                                .flex_1()
                                .min_w_0()
                                .rounded(px(4.))
                                .bg(rgb(p.hover))
                                .border_1()
                                .border_color(rgb(p.line))
                                .flex()
                                .items_center()
                                .child(picker),
                        ),
                );
            for (i, (slider, input)) in d.sliders.iter().zip(&d.inputs.numbers).enumerate() {
                let (_, zh, en, ..) = PARAMS[i];
                controls = controls.child(
                    row()
                        .flex_none()
                        .child(div().w(px(92.)).child(l.t(zh, en)))
                        .child(div().flex_1().child(Slider::new(slider).disabled(busy)))
                        .child(div().w(px(60.)).child(Input::new(input).disabled(busy))),
                );
            }
            right = right.child(controls.child(row().child(ctl(
                "reset",
                l.t("重置参数", "Reset parameters"),
                false,
                cx,
                |s, _, cx| s.filter_command(Reset, cx),
            ))))
        } else {
            right = right.child(muted(p,l.t("原版滤镜仅可更改菜单名称。要调整参数，请新建滤镜。","You can rename original filters. Create a custom filter to edit parameters."))).child(ctl(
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
                .child(left)
                .child(center)
                .child(right),
        )
    }
}
