use super::*;
use gpui_component::{Disableable, switch::Switch};
const KINDS: [(&str, &str, &str); 5] = [
    ("building", "建筑", "Building"),
    ("road", "道路", "Road"),
    ("map", "地图", "Map"),
    ("runtime", "运行库", "Runtime"),
    ("mixed", "混合", "Mixed"),
];
const FIELDS: [(&str, &str); 8] = [
    ("名称 · 中文", "Name · Chinese"),
    ("名称 · 英文", "Name · English"),
    ("模组 ID", "Mod ID"),
    ("版本", "Version"),
    ("作者", "Authors"),
    ("简介 · 中文", "Description · Chinese"),
    ("简介 · 英文", "Description · English"),
    ("输出目录", "Output folder"),
];
fn suggest(name: &str) -> String {
    let mut slug = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();
    if slug.is_empty() {
        slug = "mod".into()
    } else if slug.as_bytes()[0].is_ascii_digit() {
        slug.insert_str(0, "mod-")
    }
    format!("org.openscp.legacy.{slug}")
}
fn valid_id(id: &str) -> bool {
    let id = id.trim();
    (2..=128).contains(&id.len())
        && id.contains('.')
        && id.split('.').all(|name| {
            name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                && !name.ends_with('-')
                && !name.contains("--")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}
fn replace(input: &Entity<InputState>, text: String, w: &mut Window, cx: &mut Context<Studio>) {
    input.update(cx, |v, cx| v.set_value(text, w, cx))
}
fn input_block(label: &'static str, input: &Entity<InputState>, busy: bool, p: Palette) -> Div {
    stack()
        .flex_none()
        .gap_1()
        .child(muted(p, label))
        .child(Input::new(input).disabled(busy))
}
fn directory(
    label: &'static str,
    id: &'static str,
    input: &Entity<InputState>,
    busy: bool,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let entity = input.clone();
    stack().flex_none().gap_1().child(muted(p, label)).child(
        row()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(input).disabled(busy)),
            )
            .child(ctl(
                id,
                p.language.t("浏览…", "Browse…"),
                false,
                cx,
                move |s, w, cx| {
                    if s.shell.working {
                        return;
                    }
                    let entity = entity.clone();
                    let q = crate::ui::path_dialog::pick(
                        cx,
                        PathPromptOptions {
                            directories: true,
                            files: false,
                            multiple: false,
                            prompt: Some(label.into()),
                        },
                    );
                    cx.spawn_in(w, async move |this, cx| {
                        if let Ok(Ok(Some(mut files))) = q.await
                            && let Some(path) = files.pop()
                        {
                            let _ = this.update_in(cx, |s, w, cx| {
                                if !s.shell.working {
                                    replace(&entity, path.display().to_string(), w, cx);
                                    cx.notify()
                                }
                            });
                        }
                    })
                    .detach()
                },
            )),
    )
}
pub(super) struct Source {
    path: String,
    hash: Result<String, String>,
    size: u64,
}
pub(super) fn source(a: &Services, path: String) -> Source {
    match a.block_on(convert::distribution_convert_inspect(path.clone())) {
        Ok(v) => Source {
            path: destination(&v.path),
            hash: Ok(v.sha256),
            size: v.size,
        },
        Err(e) => Source {
            path,
            hash: Err(error_text(e)),
            size: 0,
        },
    }
}
pub(super) struct Conversion {
    files: Vec<Source>,
    kind: usize,
    suggested: String,
    id_touched: bool,
    fields: [Entity<InputState>; 8],
    baseline: Value,
    pub(super) art: art::Artwork,
}
impl Conversion {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let fields = std::array::from_fn(|i| field(w, cx, if i == 3 { "1.0.0" } else { "" }));
        let mut d = Self {
            files: vec![],
            kind: 0,
            suggested: String::new(),
            id_touched: false,
            fields,
            baseline: Value::Null,
            art: Default::default(),
        };
        for (index, input) in d.fields.iter().enumerate() {
            use gpui_component::input::InputEvent;
            cx.subscribe_in(input, w, move |s, _, ev: &InputEvent, w, cx| {
                if !matches!(ev, InputEvent::Change) {
                    return;
                }
                let c = &mut library(s).convert;
                if index == 2 && val(&c.fields[2], cx) != c.suggested {
                    c.id_touched = true
                }
                if index < 2 && !c.id_touched {
                    let zh = val(&c.fields[0], cx);
                    let en = val(&c.fields[1], cx);
                    let next = suggest(if zh.is_empty() { &en } else { &zh });
                    if next != c.suggested {
                        c.suggested = next.clone();
                        replace(&c.fields[2], next, w, cx);
                    }
                }
                cx.notify();
            })
            .detach();
        }
        d.baseline = d.params(cx);
        d
    }
    fn params(&self, cx: &App) -> Value {
        let value = |i: usize| val(&self.fields[i], cx).trim().to_owned();
        let pictures = self.art.json(cx);
        let localized = |index: usize| {
            let mut v = json!({});
            for (i, key) in ["zh-CN", "en-US"].into_iter().enumerate() {
                let text = val(&self.fields[index + i], cx);
                if !text.trim().is_empty() {
                    v[key] = json!(text)
                }
            }
            v
        };
        json!({
            "sources":self.files.iter().filter(|s|s.hash.is_ok()).map(|s|&s.path).collect::<Vec<_>>(),
            "id":value(2),"version":value(3),"name":localized(0),
            "description":localized(5),
            "authors":value(4).split([',','，',';','；']).map(str::trim).filter(|s|!s.is_empty()).collect::<Vec<_>>(),
            "kind":KINDS[self.kind].0,"avatar":pictures["avatar"],"gallery":pictures["gallery"],"destination":value(7),
        })
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.params(cx) != self.baseline
    }
    pub(super) fn add(
        &mut self,
        items: Vec<Source>,
        _l: Locale,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        for file in items {
            if let Some(existing) = self
                .files
                .iter_mut()
                .find(|f| f.path.eq_ignore_ascii_case(&file.path))
            {
                *existing = file
            } else {
                self.files.push(file)
            }
        }
        if let Some(first) = self.files.iter().find(|v| v.hash.is_ok())
            && let Some(name) = Path::new(&first.path).file_stem().and_then(|s| s.to_str())
        {
            if val(&self.fields[0], cx).is_empty() && val(&self.fields[1], cx).is_empty() {
                for input in &self.fields[..2] {
                    replace(input, name.into(), w, cx)
                }
            }
            if val(&self.fields[2], cx).is_empty() && !self.id_touched {
                self.suggested = suggest(name);
                replace(&self.fields[2], self.suggested.clone(), w, cx)
            }
        }
    }
    fn issue(&self, l: Locale, cx: &App) -> Option<&'static str> {
        if !self.files.iter().any(|f| f.hash.is_ok()) {
            Some(l.t(
                "请添加有效的 .package 或 .egb 文件。",
                "Add a valid .package or .egb file.",
            ))
        } else if self.fields[..2]
            .iter()
            .all(|f| val(f, cx).trim().is_empty())
        {
            Some(l.t(
                "请至少填写一种语言的名称。",
                "Enter a name in at least one language.",
            ))
        } else if !valid_id(&val(&self.fields[2], cx)) {
            Some(l.t(
                "请填写有效的反向域名标识，例如 org.example.mod。",
                "Enter a reverse-domain ID such as org.example.mod.",
            ))
        } else if semver::Version::parse(val(&self.fields[3], cx).trim()).is_err() {
            Some(l.t(
                "请输入有效的版本号，例如 1.0.0。",
                "Enter a valid version such as 1.0.0.",
            ))
        } else {
            None
        }
    }
    pub(super) fn view(&self, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let issue = self.issue(l, cx);
        let valid: Vec<_> = self.files.iter().filter(|v| v.hash.is_ok()).collect();
        let mut left = scroll("dist-legacy-files");
        for (i, f) in self.files.iter().enumerate() {
            let mut line = stack()
                .flex_none()
                .gap_1()
                .border_b_1()
                .border_color(rgb(p.line))
                .py_2()
                .child(
                    row()
                        .child(
                            div()
                                .truncate()
                                .flex_1()
                                .child(filename(&f.path).to_owned()),
                        )
                        .child(muted(p, size(f.size)))
                        .child(ctl(
                            ("remove-source", i),
                            "×",
                            false,
                            cx,
                            move |s, _, cx| {
                                if !s.shell.working {
                                    library(s).convert.files.remove(i);
                                    cx.notify()
                                }
                            },
                        )),
                )
                .child(row().child(
                    path_text(p, ("scmod-convert-source", i), &f.path).text_color(rgb(p.muted)),
                ));
            line = line.child(match &f.hash {
                Ok(hash) => muted(p, hash.clone()).truncate(),
                Err(e) => muted(p, localized_error(e, l)).text_color(rgb(p.danger)),
            });
            left = left.child(line)
        }
        if self.files.is_empty() {
            left = left.child(muted(
                p,
                l.t(
                    "拖入或选择 .package / .egb 文件后，会列在这里等待打包。",
                    "Dropped or chosen .package / .egb files are listed here before packaging.",
                ),
            ))
        }
        let left = panel(p)
            .flex_1()
            .child(heading(format!(
                "{}  {} · {}",
                l.t("待打包文件", "Package contents"),
                valid.len(),
                size(valid.iter().map(|s| s.size).sum())
            )))
            .child(row().flex_wrap().child(ctl(
                "dist-legacy-clear",
                l.t("清空", "Clear"),
                false,
                cx,
                |s, _, cx| {
                    if !s.shell.working {
                        library(s).convert.files.clear();
                        cx.notify()
                    }
                },
            )))
            .child(left);
        let mut kind = row().flex_wrap().flex_none();
        for (i, (_, zh, en)) in KINDS.iter().enumerate() {
            kind = kind.child(ctl(
                ("dist-kind", i),
                l.t(zh, en),
                self.kind == i,
                cx,
                move |s, _, cx| {
                    if !s.shell.working {
                        library(s).convert.kind = i;
                        cx.notify()
                    }
                },
            ))
        }
        let mut form = scroll("dist-legacy-fields").gap_2().child(kind);
        for (i, (zh, en)) in FIELDS.iter().enumerate() {
            let label = l.t(zh, en);
            let value = &self.fields[i];
            form = form.child(if i == 7 {
                directory(label, "dist-destination", value, busy, p, cx)
            } else {
                input_block(label, value, busy, p)
            })
        }
        if val(&self.fields[7], cx).trim().is_empty()
            && let Some(dir) = valid.first().and_then(|src| Path::new(&src.path).parent())
        {
            form = form.child(
                row().flex_none()
                    .child(muted(p, l.t("默认输出目录", "Default output folder")).flex_none())
                    .child(path_text(p, "scmod-default-output", &dir.to_string_lossy())
                        .text_color(rgb(p.muted))),
            );
        }
        if valid
            .iter()
            .any(|f| f.path.to_ascii_lowercase().ends_with(".egb"))
        {
            form = form.child(muted(
                p,
                l.t(
                    "此模组包含存档，安装时需要指定存档根目录。",
                    "This mod contains saves. Choose a save directory at installation.",
                ),
            ));
        }
        form = form.child(self.art.view(false, p, busy, cx));
        let right = panel(p)
            .flex_1()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(heading(l.t("模组信息", "Mod details")))
                    .child(
                        ctl(
                            "dist-archive-build",
                            l.t("生成 .scmod", "Create .scmod"),
                            true,
                            cx,
                            |s, w, cx| s.build_archive(w, cx),
                        )
                        .debug_selector(|| "scmod-convert-build".into())
                        .when(busy || issue.is_some(), |b| {
                            b.opacity(0.45).cursor_default()
                        }),
                    ),
            )
            .when_some(issue, |v, e| v.child(muted(p, e)))
            .child(form);
        div()
            .flex()
            .flex_1()
            .gap_2()
            .min_h_0()
            .child(left)
            .child(right)
    }
}
pub(super) fn build(
    a: &Services,
    request: convert::ConvertRequest,
    expected: &[String],
    l: Locale,
) -> Result<Candidate, CommandError> {
    if request.sources.len() != expected.len() {
        return Err(invalid("convert.noSources"));
    }
    for (path, digest) in request.sources.iter().zip(expected) {
        let input = a.block_on(convert::distribution_convert_inspect(path.clone()))?;
        if &input.sha256 != digest {
            return Err(invalid(format!(
                "{}  {}",
                l.t(
                    "源文件已更改，请重新添加。",
                    "Source changed. Add the file again."
                ),
                path
            )));
        }
    }
    let result = a.block_on(convert::distribution_convert_build(request))?;
    let archive = inspect(a, string(&result["path"]).to_owned());
    if !archive
        .preview
        .as_ref()
        .is_ok_and(|v| v["sha256"] == result["sha256"])
    {
        return Err(invalid(
            l.t("压缩包回读校验失败。", "Archive readback failed."),
        ));
    }
    Ok(archive)
}
pub(super) struct Config {
    pub(super) project: String,
    status: dist::DistributionStatus,
    local_expanded: bool,
    autosave: Option<uuid::Uuid>,
    version: Entity<InputState>,
    directory: Entity<InputState>,
    saves: Entity<InputState>,
    enabled: bool,
    pub(super) art: art::Artwork,
    baseline: Value,
}
impl Config {
    fn params(&self, cx: &App) -> Value {
        json!({"enabled":self.enabled,"project":self.project,"revision":self.status.revision,
        "deploymentDirectory":val(&self.directory,cx).trim(),"saveDirectory":val(&self.saves,cx).trim(),
        "version":val(&self.version,cx).trim(),"presentation":self.art.json(cx)})
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.params(cx) != self.baseline
    }
    fn validation(&self, l: Locale, cx: &App) -> Option<&'static str> {
        if semver::Version::parse(val(&self.version, cx).trim()).is_err() {
            return Some(l.t(
                "请输入有效版本号，例如 1.2.0 或 1.2.0-beta.1。",
                "Enter a valid version such as 1.2.0 or 1.2.0-beta.1.",
            ));
        }
        for input in [&self.directory, &self.saves] {
            let text = val(input, cx);
            let text = text.trim();
            if !text.is_empty()
                && (text.chars().any(|c| c < ' ')
                    || !(std::path::Path::new(text).is_absolute() || text.starts_with('/')))
            {
                return Some(l.t(
                    "请输入完整的绝对目录，留空则使用全局目录。",
                    "Enter an absolute directory or leave it blank to use the configured folder.",
                ));
            }
        }
        None
    }
    fn create(
        project: String,
        status: dist::DistributionStatus,
        art: art::Images,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) -> Self {
        let mut result = Self {
            project,
            enabled: status.enabled,
            local_expanded: false,
            autosave: None,
            version: field(w, cx, status.version.clone()),
            directory: field(w, cx, status.deployment_directory.clone()),
            saves: field(w, cx, status.save_directory.clone()),
            status,
            art: art::Artwork::mount(art, w, cx),
            baseline: Value::Null,
        };
        for input in [&result.version, &result.directory, &result.saves] {
            Studio::watch_distribution_input(input, w, cx);
        }
        result.art.watch_captions(w, cx);
        result.baseline = result.params(cx);
        result
    }
}
fn read_config(
    a: &Services,
    project: &str,
) -> Result<(dist::DistributionStatus, art::Images), CommandError> {
    let status = a.block_on(dist::distribution_status(&a.state, project.into()))?;
    let pictures = art::read(
        a,
        project,
        &serde_json::to_value(&status.presentation).map_err(invalid)?,
    );
    Ok((status, pictures))
}
impl Studio {
    fn build_archive(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = &self.shell.support.library.convert;
        if d.issue(l, cx).is_some() {
            return;
        }
        let params = d.params(cx);
        let request = serde_json::from_value(params.clone());
        let request = match request {
            Ok(r) => r,
            Err(e) => {
                self.failed = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        let hashes = d
            .files
            .iter()
            .filter_map(|f| f.hash.clone().ok())
            .collect::<Vec<_>>();
        self.distribution_job(
            w,
            cx,
            move |a| {
                build(a, request, &hashes, l)
                    .map_err(|e| invalid(localized_error(&error_text(e), l)))
            },
            move |s, archive, w, cx| {
                let d = library(s);
                d.convert.baseline = params;
                d.message = Some(Receipt::Created(archive.path.clone()));
                d.include(vec![archive], w, cx)
            },
        )
    }
    pub(in crate::ui::shell) fn load_distribution_config(
        &mut self,
        reset: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .map(|p| p.rel_path.clone())
        else {
            return;
        };
        if let Some(old) = &self.shell.support.library.project
            && old.changed(cx)
        {
            if !reset {
                return;
            }
            let answer = w.prompt(
                PromptLevel::Warning,
                l.t(
                    "放弃未保存的分发设置并重载？",
                    "Discard unsaved distribution settings and reload?",
                ),
                None,
                &[l.t("取消", "Cancel"), l.t("放弃", "Discard")],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if let Ok(1) = answer.await {
                    let _ = this.update_in(cx, |s, w, cx| {
                        library(s).project = None;
                        s.load_distribution_config(false, w, cx)
                    });
                }
            })
            .detach();
            return;
        }
        library(self).project = None;
        let name = project.clone();
        self.distribution_job(
            w,
            cx,
            move |a| read_config(a, &name),
            move |s, (status, art), w, cx| {
                library(s).project = Some(Config::create(project, status, art, w, cx));
            },
        )
    }
    fn current_distribution_project(&self) -> bool {
        self.shell
            .support
            .library
            .project
            .as_ref()
            .is_some_and(|d| {
                self.shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|pr| pr.rel_path == d.project)
            })
    }
    pub(in crate::ui::shell) fn distribution_installable(&self, cx: &App) -> bool {
        self.current_distribution_project()
            && self
                .shell
                .support
                .library
                .project
                .as_ref()
                .is_some_and(|d| {
                    d.status.installable && d.status.artifact.is_some() && !d.changed(cx)
                })
    }
    pub(super) fn watch_distribution_input(
        input: &Entity<InputState>,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) {
        use gpui_component::input::InputEvent;
        cx.subscribe_in(input, w, |s, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                s.schedule_distribution_save(w, cx);
            }
        })
        .detach();
    }
    pub(super) fn schedule_distribution_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.current_distribution_project() {
            return;
        }
        let l = self.language;
        let Some(d) = library(self).project.as_mut() else {
            return;
        };
        d.autosave = None;
        if !d.changed(cx) || d.validation(l, cx).is_some() {
            cx.notify();
            return;
        }
        let ticket = uuid::Uuid::new_v4();
        d.autosave = Some(ticket);
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(300))
                .await;
            let _ = this.update_in(cx, |s, w, cx| {
                if !s.current_distribution_project()
                    || !s
                        .shell
                        .support
                        .library
                        .project
                        .as_ref()
                        .is_some_and(|d| d.autosave == Some(ticket) && d.changed(cx))
                {
                    return;
                }
                if s.shell.working {
                    s.schedule_distribution_save(w, cx);
                } else {
                    s.save_distribution_config(w, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
    pub(in crate::ui::shell) fn save_project_metadata(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.current_distribution_project()
            && self
                .shell
                .support
                .library
                .project
                .as_ref()
                .is_some_and(|d| d.changed(cx))
        {
            self.save_distribution_then(w, cx, true)
        } else {
            self.commit_metadata(false, cx)
        }
    }
    fn save_distribution_config(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.save_distribution_then(w, cx, false)
    }
    fn save_distribution_then(&mut self, w: &mut Window, cx: &mut Context<Self>, metadata: bool) {
        if self.shell.working || !self.current_distribution_project() {
            return;
        }
        if let Some(d) = &mut library(self).project {
            d.autosave = None;
        }
        if let Some(error) = self
            .shell
            .support
            .library
            .project
            .as_ref()
            .and_then(|d| d.validation(self.language, cx))
        {
            self.failed = Some(error.into());
            cx.notify();
            return;
        }
        let l = self.language;
        if self.shell.text_changed(cx) || self.shell.flow.changed(cx) || self.changed() {
            self.failed = Some(
                l.t(
                    "请先保存文件、项目和场景编辑。",
                    "Save file, project and scene edits first.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let Some(d) = &self.shell.support.library.project else {
            return;
        };
        let params = d.params(cx);
        let project = d.project.clone();
        let mut saved = params.clone();
        self.distribution_job(
            w,
            cx,
            move |a| {
                let request = serde_json::from_value(params).map_err(invalid)?;
                let status = a.block_on(dist::distribution_save(&a.state, request))?;
                Ok((project, status))
            },
            move |s, (project, status), w, cx| {
                if s.shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|v| v.rel_path == project)
                {
                    s.shell.flow.clear(cx)
                }
                if let Some(d) = &mut library(s).project
                    && d.project == project
                {
                    saved["revision"] = json!(status.revision);
                    d.baseline = saved;
                    d.status = status;
                    if d.changed(cx) {
                        s.schedule_distribution_save(w, cx);
                    } else if metadata && s.current_distribution_project() {
                        s.commit_metadata(false, cx);
                    } else {
                        s.saved = true;
                    }
                }
            },
        )
    }
    pub(in crate::ui::shell) fn install_project_copy(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working || !self.current_distribution_project() {
            return;
        }
        let Some(d) = &self.shell.support.library.project else {
            return;
        };
        let l = self.language;
        if d.changed(cx)
            || self.shell.text_changed(cx)
            || self.shell.flow.changed(cx)
            || self.changed()
        {
            self.failed = Some(l.t("请先保存修改。", "Save your changes first.").into());
            cx.notify();
            return;
        }
        let Some(artifact) = d.status.artifact.clone().filter(|_| d.status.installable) else {
            return;
        };
        let project = d.project.clone();
        let before = d.status.clone();
        let detail = format!(
            "{}\n{}\n{}\n{}",
            project, artifact, before.deployment_directory, before.save_directory
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "将最近构建的模组安装到所列目录？同一模组的旧版本可能被替换。",
                "Install the latest build in these folders? An earlier version may be replaced.",
            ),
            Some(&detail),
            &[l.t("取消", "Cancel"), l.t("安装", "Install")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    if s.shell.working
                        || !s.current_distribution_project()
                        || !s
                            .shell
                            .support
                            .library
                            .project
                            .as_ref()
                            .is_some_and(|d| d.project == project && !d.changed(cx))
                        || s.shell.flow.changed(cx)
                        || s.shell.text_changed(cx)
                        || s.changed()
                    {
                        return;
                    }
                    s.reviewed_install(
                        std::sync::Arc::new(move |a, review| {
                            let current =
                                a.block_on(dist::distribution_status(&a.state, project.clone()))?;
                            if !current.installable
                                || current.revision != before.revision
                                || current.artifact != before.artifact
                                || current.deployment_directory != before.deployment_directory
                                || current.save_directory != before.save_directory
                            {
                                return Err(invalid(l.t(
                                    "分发设置已变化，请重载。",
                                    "Distribution settings changed. Reload the project.",
                                )));
                            }
                            a.block_on(dist::install_project_reviewed(
                                &a.state,
                                project.clone(),
                                artifact.clone(),
                                review,
                            ))
                        }),
                        Default::default(),
                        w,
                        cx,
                    )
                });
            }
        })
        .detach()
    }
    pub(in crate::ui::shell) fn project_distribution_view(
        &self,
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let l = p.language;
        let busy = self.shell.working;
        let header = stack().flex_none().gap_1().border_b_1().border_color(rgb(p.line)).pb_4()
            .child(heading(l.t("打包与安装","Packaging and installation")))
            .child(muted(p,l.t("配置分发包版本与展示信息，安装位置由目标游戏实例决定。","Set the package version and presentation. The target game instance determines the installation folders.")));
        let Some(d) = &self.shell.support.library.project else {
            return panel(p).child(header).child(muted(
                p,
                if busy {
                    l.t("正在加载…", "Loading…")
                } else {
                    l.t(
                        "选择工作台项目后打开项目分发。",
                        "Choose a project to edit its distribution settings.",
                    )
                },
            ));
        };
        let same = self.current_distribution_project();
        let blocked = busy || !same;
        let changed = d.changed(cx);
        let largetext = |text: &'static str| heading(text).text_size(px(12.));
        let toggle = row()
            .justify_between()
            .flex_none()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.bg))
            .px_3()
            .py_2()
            .child(
                stack()
                    .flex_1()
                    .gap_1()
                    .child(largetext(l.t("打包为 .scmod", "Package as .scmod")))
                    .child(muted(
                        p,
                        l.t(
                            "每次构建完成后生成分发用的 .scmod 安装包。",
                            "Create a .scmod installer after each build.",
                        ),
                    )),
            )
            .child(
                div().debug_selector(|| "studio-dist-toggle".into()).child(
                    Switch::new("dist-enabled")
                        .checked(d.enabled)
                        .disabled(blocked)
                        .on_click(cx.listener(|s, v: &bool, w, cx| {
                            if !s.shell.working
                                && s.current_distribution_project()
                                && let Some(project) = &mut library(s).project
                            {
                                project.enabled = *v;
                                s.schedule_distribution_save(w, cx);
                            }
                        })),
                ),
            );
        let mut form=panel(p).flex_none().gap_4()
          .child(header).child(toggle)
          .child(stack().gap_1().flex_none().child(largetext(l.t("安装位置（随目标游戏实例解析）","Install location (target game instance)")))
            .child(muted(p,l.t("资源包安装到所选实例的 SimCityData，存档导入该实例指定的存档根目录。安装器根据包内的目标声明定位，无需沿用作者的磁盘路径。","Packages go into the selected instance’s SimCityData folder. Saves go into its configured save folder. The installer resolves the destinations without using the author’s local paths."))))
          .child(row().flex_none().child(row().id("dist-local").cursor_pointer().map(crate::ui::pressable).debug_selector(||"studio-dist-local".into())
           .child(gpui_component::Icon::default().path(if d.local_expanded{"lucide/ChevronDown.svg"}else{"lucide/ChevronRight.svg"}).size(px(14.)))
           .child(largetext(l.t("本机试装目录（可选）","Local test installation folders (optional)")))
           .on_click(cx.listener(|s,_,_,cx|{
               if let Some(d)=&mut library(s).project {
                   d.local_expanded=!d.local_expanded;
                   cx.notify()
               }
           }))));
        if d.local_expanded {
            form=form.child(muted(p,l.t("仅用于在本机试装，不写入 SCMOD 安装清单。通过启动器安装时，使用启动器所选游戏实例的目录。留空也可以构建和分发。","For local testing only. These folders stay out of the SCMOD manifest. The launcher uses the selected game instance. You can build and distribute with these fields empty.")))
            .child(row().flex_wrap().flex_none().gap_4()
              .child(directory(l.t("本机试装 SimCityData","Local SimCityData"),"dist-deploy",&d.directory,blocked,p,cx).flex_1().min_w(px(270.)).debug_selector(||"studio-dist-deploy".into()))
              .child(directory(l.t("本机试装存档根目录","Local save folder"),"dist-saves",&d.saves,blocked,p,cx).flex_1().min_w(px(270.))));
        }
        if d.status.requires_save_directory {
            form = form.child(muted(
                p,
                l.t(
                    "该构建包含存档，请在安装前设置存档目录。",
                    "Set the save directory before installing this build.",
                ),
            ))
        }
        let invalid = d.validation(l, cx);
        form=form.child(stack().flex_none().gap_1().w(relative(0.5)).min_w(px(235.)).max_w_full()
          .child(largetext(l.t("模组版本号","Mod version"))).child(Input::new(&d.version).disabled(blocked))
          .child(muted(p,l.t("使用语义版本号，例如 1.2.0。自动保存到 package.json，重新构建后写入 SCMOD。更新版本不会改变模组 ID。","Use a semantic version such as 1.2.0. It saves to package.json automatically and appears in SCMOD after rebuilding. Updating the version keeps the mod ID."))))
          .when_some(invalid,|v,msg|v.child(muted(p,msg).text_color(rgb(p.danger))))
          .child(d.art.view(true,p,blocked,cx));
        if let Some(name) = &d.status.artifact {
            form = form.child(path_detail(p, l.t("最近构建", "Latest build"), "dist-latest-build", name))
        }
        let mut footer = row()
            .border_t_1()
            .border_color(rgb(p.line))
            .pt_3()
            .flex_none()
            .flex_wrap()
            .child(
                muted(
                    p,
                    if !same {
                        l.t(
                            "当前项目已切换，请重新加载。",
                            "The selected project changed. Reload settings.",
                        )
                    } else if busy {
                        l.t("正在保存…", "Saving…")
                    } else if changed && d.autosave.is_some() {
                        l.t("有待自动保存的更改…", "Pending automatic save…")
                    } else if changed {
                        l.t("有未保存的更改。", "There are unsaved changes.")
                    } else {
                        l.t(
                            "修改后自动保存，图片更新后需重新构建 SCMOD。",
                            "Changes save automatically. Rebuild SCMOD after updating images.",
                        )
                    },
                )
                .flex_1(),
            )
            .child(ctl(
                "dist-reload",
                if same {
                    l.t("重载", "Reload")
                } else {
                    l.t("切换到当前项目", "Use current project")
                },
                false,
                cx,
                |s, w, cx| s.load_distribution_config(true, w, cx),
            ))
            .when(changed && same && invalid.is_none(), |v| {
                v.child(ctl(
                    "dist-save",
                    l.t("保存设置", "Save settings"),
                    true,
                    cx,
                    |s, w, cx| s.save_distribution_config(w, cx),
                ))
            });
        if self.distribution_installable(cx) {
            footer = footer.child(ctl(
                "dist-install-project",
                l.t("安装构建产物…", "Install build…"),
                false,
                cx,
                |s, w, cx| s.install_project_copy(w, cx),
            ));
        }
        stack().flex_1().child(
            scroll("dist-settings")
                .gap_4()
                .child(form.child(footer))
                .child(self.project_metadata_view(p, cx))
                .when(self.shell.project.kind_name == "picture_filter", |v| {
                    v.child(self.filter_settings_view(p, cx))
                }),
        )
    }
}

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[::core::prelude::v1::test]
fn studio_distribution_settings_collapse_autosave_and_project_guard() {
    use gpui::{AppContext, TestAppContext, VisualTestContext};
    use std::fs;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/studio-map-edge-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    drop(sc_store::Store::open(root.join("openscp.db")).unwrap());
    let app = Arc::new(
        Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root.clone(),
        })
        .unwrap(),
    );
    let item = app
        .block_on(mod_project_create(
            &app.state,
            ModProjectCreateRequest {
                name: "Studio distribution".into(),
                author: Some("OpenSCP".into()),
                description: None,
                group_id: None,
                mod_type: Some("road".into()),
            },
        ))
        .unwrap();
    let name = item.rel_path.clone();
    let read = || {
        app.block_on(dist::distribution_status(&app.state, name.clone()))
            .unwrap()
    };
    let before = read();
    let mut platform = TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let timer = platform.executor();
    let mut view = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let state = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            s.shell.compact = true;
            s.shell.services = Some(app.clone());
            s.shell.project.selected = Some(item);
            s.shell.project.kind_name = "road".into();
            s.shell.page = Page::Files;
            s
        });
        view = Some(state.clone());
        gpui_component::Root::new(state, w, cx)
    });
    let view = view.unwrap();
    cx.simulate_resize(gpui::size(px(1440.), px(960.)));
    cx.run_until_parked();
    let click = |cx: &mut VisualTestContext, id: &'static str| {
        let b = cx.debug_bounds(id).expect(id);
        cx.simulate_click(b.center(), Default::default());
        cx.run_until_parked();
    };
    click(cx, "repo-settings");
    assert!(cx.debug_bounds("studio-dist-deploy").is_none());
    click(cx, "studio-dist-local");
    assert!(cx.debug_bounds("studio-dist-deploy").is_some());
    click(cx, "studio-dist-toggle");
    timer.advance_clock(std::time::Duration::from_millis(299));
    cx.run_until_parked();
    assert_eq!(read().enabled, before.enabled);
    timer.advance_clock(std::time::Duration::from_millis(2));
    cx.run_until_parked();
    assert_ne!(read().enabled, before.enabled);
    assert!(cx.debug_bounds("studio-dist-deploy").is_some());
    let edit = |cx: &mut VisualTestContext, value: &str| {
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                let field = library(s).project.as_ref().unwrap().version.clone();
                replace(&field, value.into(), w, cx);
            })
        });
        cx.run_until_parked();
        timer.advance_clock(std::time::Duration::from_millis(301));
        cx.run_until_parked();
    };
    edit(cx, "1.2");
    assert_eq!(read().version, before.version);
    edit(cx, "1.2.3-beta.4");
    assert_eq!(read().version, "1.2.3-beta.4");
    cx.simulate_resize(gpui::size(px(1620.), px(2100.)));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!view.read(cx).shell.other_changed(cx)));
    let icon = cx.debug_bounds("image-drop-icon").unwrap();
    let gallery = cx.debug_bounds("image-drop-gallery").unwrap();
    assert!(icon.right() <= gallery.left() && gallery.size.height > px(70.));
    // GPUI only exposes an empty ExternalPaths constructor to clients. Exercise
    // native hit-testing separately from the real image import and readback below.
    let check_drop = |cx: &mut VisualTestContext, target: &'static str| {
        let position = cx.debug_bounds(target).unwrap().center();
        cx.simulate_event(gpui::FileDropEvent::Entered {
            position,
            paths: Default::default(),
        });
        cx.simulate_event(gpui::FileDropEvent::Pending { position });
        cx.simulate_event(gpui::FileDropEvent::Submit { position });
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                assert_eq!(s.failed.take().as_deref(), Some("请从本机拖入图片文件。"), "{target}");
                cx.notify();
            });
        });
        cx.run_until_parked();
    };
    check_drop(cx, "image-drop-icon");
    check_drop(cx, "image-drop-gallery");
    let import = |cx: &mut VisualTestContext, avatar: bool, colors: &[u8]| {
        let paths = colors.iter().map(|&red| {
            let path = root.join(format!("drag-{red}.png"));
            image::RgbaImage::from_pixel(32, 32, image::Rgba([red, 35, 40, 255]))
                .save(&path).unwrap();
            path
        }).collect();
        cx.update(|w, cx| {
            view.update(cx, |s, cx| s.artwork_files(true, avatar, Some(paths), w, cx))
        });
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        cx.update(|_, cx| assert_eq!(view.read(cx).failed, None));
        timer.advance_clock(std::time::Duration::from_millis(301));
        cx.run_until_parked();
        read().presentation
    };
    let first = import(cx, true, &[100]).avatar.unwrap();
    let replacement = import(cx, true, &[200]).avatar.unwrap();
    assert_ne!(first, replacement);
    let batch = import(cx, false, &[10, 20]);
    assert_eq!(batch.gallery.len(), 2);
    let appended = import(cx, false, &[20, 30]);
    assert_eq!(appended.gallery.len(), 3);
    assert_eq!(appended.avatar, Some(replacement));
    assert_eq!(appended.gallery[0].path, batch.gallery[0].path);
    assert_eq!(appended.gallery[1].path, batch.gallery[1].path);
    check_drop(cx, "gallery-stage");
    click(cx, "studio-meta-desc");
    cx.simulate_input("Editor test");
    cx.run_until_parked();
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            assert!(s.shell.other_changed(cx));
            assert!(!s.close(w, cx));
        })
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("继续编辑");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(view.read(cx).shell.other_changed(cx)));
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            let f = library(s).project.as_ref().unwrap().version.clone();
            replace(&f, "1.2.4".into(), w, cx);
        })
    });
    cx.run_until_parked();
    click(cx, "studio-save-metadata");
    assert_eq!(read().version, "1.2.4");
    cx.update(|_, cx| assert!(!view.read(cx).shell.other_changed(cx)));
    cx.update(|_, cx| {
        assert_eq!(
            view.read(cx)
                .shell
                .project
                .selected
                .as_ref()
                .unwrap()
                .description
                .as_deref(),
            Some("Editor test")
        )
    });
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            s.change_language(cx);
            let d = library(s).project.as_mut().unwrap();
            d.status.installable = true;
            d.status.artifact = Some("temporary.scmod".into());
            assert!(s.distribution_installable(cx));
            s.shell.project.selected.as_mut().unwrap().rel_path = "Other project".into();
            assert!(!s.distribution_installable(cx));
        })
    });
}

#[cfg(all(test, feature = "overview-tests"))]
#[::core::prelude::v1::test]
fn studio_distribution_convert_gallery_and_library() {
    struct Fixture(Entity<Studio>);
    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = *cx.global::<Palette>();
            self.0.update(cx, |s, cx| {
                stack().size_full().child(s.distribution_view(p, cx))
            })
        }
    }
    let mut platform = gpui::TestAppContext::single();
    platform.update(|cx| {
        gpui_component::init(cx);
        apply_controls(Palette::new(Locale(false), true), cx);
    });
    let mut owned = None;
    let (_, cx) = platform.add_window_view(|w, cx| {
        let owner = cx.new(|cx| {
            let mut s = Studio::new(w, cx);
            s.smoke = true;
            let lib = library(&mut s);
            lib.tab = PageTab::Convert;
            lib.convert.add(
                vec![
                    Source {
                        path: "First Road.package".into(),
                        size: 23,
                        hash: Ok("hash".into()),
                    },
                    Source {
                        path: "invalid.package".into(),
                        size: 7,
                        hash: Err("convert.invalidPackage".into()),
                    },
                ],
                Locale(false),
                w,
                cx,
            );
            lib.convert.art = art::test_images(w, cx);
            s
        });
        owned = Some(owner.clone());
        let pane = cx.new(|cx| {
            cx.observe(&owner, |_, _, cx| cx.notify()).detach();
            Fixture(owner)
        });
        gpui_component::Root::new(pane, w, cx)
    });
    let view = owned.unwrap();
    cx.simulate_resize(gpui::size(px(2100.), px(2000.)));
    cx.run_until_parked();
    let click = |id: &'static str, cx: &mut gpui::VisualTestContext| {
        let b = cx.debug_bounds(id).expect(id);
        cx.simulate_click(b.center(), Default::default());
        cx.run_until_parked();
    };
    let current = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| view.read(cx).shell.support.library.convert.art.cursor)
    };
    let params = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| view.read(cx).shell.support.library.convert.params(cx))
    };
    let req = params(cx);
    assert_eq!(req["sources"], json!(["First Road.package"]));
    assert_eq!(req["name"]["zh-CN"], "First Road");
    assert_eq!(req["name"]["en-US"], "First Road");
    assert_eq!(req["id"], "org.openscp.legacy.first-road");
    assert_eq!(req["avatar"], "avatar.png");
    click("studio-dist-remove-icon", cx);
    assert!(params(cx)["avatar"].is_null());
    let gallery = cx.debug_bounds("gallery-stage").unwrap();
    assert!(gallery.size.height > px(70.));
    let first = cx.debug_bounds("gallery-preview-0").unwrap();
    assert!(first.size.width > px(90.) && gallery.contains(&first.center()));
    click("gallery-prev", cx);
    assert_eq!(current(cx), 2);
    assert!(gallery.contains(&cx.debug_bounds("gallery-preview-2").unwrap().center()));
    click("gallery-next", cx);
    assert_eq!(current(cx), 0);
    click("gallery-stage", cx);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    assert_eq!(current(cx), 1);
    click("gallery-caption-zh-CN", cx);
    cx.simulate_input("第二张");
    cx.run_until_parked();
    click("gallery-caption-en-US", cx);
    cx.simulate_input("Slide two");
    cx.run_until_parked();
    click("gallery-up", cx);
    assert_eq!(current(cx), 0);
    let req = params(cx);
    assert_eq!(req["gallery"][0]["path"], "two.png");
    assert_eq!(req["gallery"][0]["caption"]["fr-FR"], "autre");
    assert_eq!(req["gallery"][0]["caption"]["zh-CN"], "第二张");
    assert_eq!(req["gallery"][0]["caption"]["en-US"], "Slide two");
    click("gallery-thumb-2", cx);
    click("gallery-remove", cx);
    assert_eq!(current(cx), 1);
    assert_eq!(params(cx)["gallery"].as_array().unwrap().len(), 2);
    cx.update(|_, cx| {
        view.update(cx, |s, cx| {
            let files=(0..1024).map(|i|json!({
                "name":format!("sample-{i}.package"),"present":i%2==0,"size":i,"sha256":format!("{i:064x}")
            })).collect::<Vec<_>>();
            let installed = json!({"id":"test.legacy","directory":"offline","files":files});
            let root = format!(r"\\?\D:\{}SimCityData", r"SimCity\mods\".repeat(24));
            s.apply_inventory((vec![installed], vec![], root));
            library(s).tab = PageTab::Library;
            cx.notify()
        })
    });
    cx.run_until_parked();
    let path = cx.debug_bounds("scmod-deployment-path").unwrap();
    let dropzone = cx.debug_bounds("scmod-dropzone").unwrap();
    assert!(path.size.width > px(80.) && path.size.height <= px(24.), "{path:?}");
    assert!(path.right() <= dropzone.right() + px(1.));
    click("scmod-installed-0", cx);
    assert!(cx.debug_bounds("scmod-legacy-metadata").is_some());
    let viewport = cx.debug_bounds("scmod-document").unwrap();
    let details = cx.update(|_, cx| view.read(cx).shell.support.library.details.clone());
    assert_eq!(details.item_count(), 1025);
    assert!(details.bounds_for_item(1024).is_none());
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: viewport.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-185.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let offset = details.logical_scroll_top();
    assert!(offset.item_ix > 0 || offset.offset_in_item > px(0.));
    for (row, target) in [(40, "scmod-file-40"), (1023, "scmod-file-1023")] {
        cx.update(|_, cx| {
            view.update(cx, |_, cx| {
                details.scroll_to(gpui::ListOffset {
                    item_ix: row,
                    offset_in_item: px(0.),
                });
                cx.notify()
            })
        });
        cx.run_until_parked();
        let bounds = cx.debug_bounds(target).expect(target);
        assert!(
            viewport.contains(&bounds.center()),
            "{target}: {bounds:?}, {viewport:?}"
        );
    }
    click("scmod-installed-0", cx);
    cx.update(|_, cx| assert!(view.read(cx).shell.support.library.selected.is_none()));
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            let mut archives = vec![];
            for path in ["A.scmod", "B.scmod"] {
                let manifest = json!({"name":{"en-US":path},"files":[{"target":"save-family"}]});
                let preview = Ok(json!({"sha256":path,"manifest":manifest}));
                archives.push(Candidate {
                    path: path.into(),
                    preview,
                });
            }
            archives.push(Candidate {
                path: "damaged.scmod".into(),
                preview: Err("scmod_file_required".into()),
            });
            library(s).include(archives, w, cx);
            cx.notify()
        })
    });
    cx.run_until_parked();
    let save_path = |i: usize, cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| view.read(cx).shell.support.library.saves_for(i, cx))
    };
    let a = cx.debug_bounds("scmod-candidate-0").unwrap();
    let b = cx.debug_bounds("scmod-candidate-1").unwrap();
    assert!(b.origin.y >= a.origin.y + a.size.height);
    assert!(cx.debug_bounds("scmod-install-0").is_some());
    assert!(cx.debug_bounds("scmod-install-1").is_some());
    assert!(cx.debug_bounds("scmod-install-2").is_some());
    click("scmod-install-2", cx);
    cx.update(|_, cx| assert!(!view.read(cx).shell.working));
    click("scmod-save-root-0", cx);
    cx.simulate_input("  isolated-A ");
    cx.run_until_parked();
    assert_eq!(save_path(0, cx), "isolated-A");
    assert_eq!(save_path(1, cx), "");
    click("scmod-save-root-1", cx);
    cx.simulate_input("isolated-B");
    cx.run_until_parked();
    assert_eq!(save_path(1, cx), "isolated-B");
    assert_eq!(save_path(0, cx), "isolated-A");
    cx.update(|w, cx| {
        view.update(cx, |s, cx| {
            let preview = Ok(json!({"manifest":{"files":[{"target":"save-family"}]}}));
            let batch = vec![Candidate {
                path: "C.scmod".into(),
                preview,
            }];
            library(s).include(batch, w, cx);
            assert_eq!(library(s).candidates.len(), 1);
            cx.notify()
        })
    });
    cx.run_until_parked();
    assert_eq!(save_path(0, cx), "isolated-B");
}
