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
                    let q = cx.prompt_for_paths(PathPromptOptions {
                        directories: true,
                        files: false,
                        multiple: false,
                        prompt: Some(label.into()),
                    });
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
            fields,
            baseline: Value::Null,
            art: Default::default(),
        };
        d.baseline = d.params(cx);
        d
    }
    fn params(&self, cx: &App) -> Value {
        let value = |i: usize| val(&self.fields[i], cx).trim().to_owned();
        let pictures = self.art.json(cx);
        json!({
            "sources":self.files.iter().map(|s|&s.path).collect::<Vec<_>>(),
            "id":value(2),"version":value(3),"name":{"zh-CN":value(0),"en-US":value(1)},
            "description":{"zh-CN":value(5),"en-US":value(6)},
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
        l: Locale,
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
                replace(&self.fields[usize::from(l.0)], name.into(), w, cx)
            }
            if val(&self.fields[2], cx).is_empty() {
                replace(&self.fields[2], suggest(name), w, cx)
            }
        }
    }
    pub(super) fn view(&self, p: Palette, busy: bool, cx: &Context<Studio>) -> Div {
        let l = p.language;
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
                .child(muted(p, f.path.clone()).truncate());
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
                    "添加或拖入 .package 与 .egb 文件。打包会保留源文件。",
                    "Add or drop .package and .egb files. Packaging keeps the originals.",
                ),
            ))
        }
        let left = panel(p)
            .flex_1()
            .child(heading(format!(
                "{}  {} · {}",
                l.t("源文件", "Source files"),
                self.files.len(),
                size(self.files.iter().map(|s| s.size).sum())
            )))
            .child(
                row()
                    .flex_wrap()
                    .child(ctl(
                        "dist-legacy-add",
                        l.t("添加文件", "Add files"),
                        false,
                        cx,
                        |s, w, cx| s.select_scmod(false, true, w, cx),
                    ))
                    .child(ctl(
                        "dist-legacy-scan",
                        l.t("扫描目录", "Scan folder"),
                        false,
                        cx,
                        |s, w, cx| s.select_scmod(true, true, w, cx),
                    ))
                    .child(ctl(
                        "dist-legacy-clear",
                        l.t("清空列表", "Clear list"),
                        false,
                        cx,
                        |s, _, cx| {
                            if !s.shell.working {
                                library(s).convert.files.clear();
                                cx.notify()
                            }
                        },
                    )),
            )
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
        form = form.child(self.art.view(false, p, busy, cx));
        let right = panel(p)
            .flex_1()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .child(heading(l.t("模组信息", "Mod details")))
                    .child(ctl(
                        "dist-archive-build",
                        l.t("生成 .scmod", "Create .scmod"),
                        true,
                        cx,
                        |s, _, cx| s.build_archive(cx),
                    )),
            )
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
        "deploymentDirectory":val(&self.directory,cx),"saveDirectory":val(&self.saves,cx),
        "version":val(&self.version,cx),"presentation":self.art.json(cx)})
    }
    pub(super) fn changed(&self, cx: &App) -> bool {
        self.params(cx) != self.baseline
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
            version: field(w, cx, status.version.clone()),
            directory: field(w, cx, status.deployment_directory.clone()),
            saves: field(w, cx, status.save_directory.clone()),
            status,
            art: art::Artwork::mount(art, w, cx),
            baseline: Value::Null,
        };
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
    fn build_archive(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = &self.shell.support.library.convert;
        if d.files.is_empty() || d.files.iter().any(|f| f.hash.is_err()) {
            self.failed = Some(
                l.t(
                    "请添加有效的文件并移除无法读取的条目。",
                    "Add valid sources and remove unreadable entries.",
                )
                .into(),
            );
            cx.notify();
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
        self.service(
            cx,
            move |a| {
                build(a, request, &hashes, l)
                    .map_err(|e| invalid(localized_error(&error_text(e), l)))
            },
            move |s, archive, _| {
                let d = library(s);
                d.convert.baseline = params;
                d.message = Some(format!(
                    "{}  {}",
                    l.t("已生成并校验", "Created and verified"),
                    archive.path
                ));
                d.include(vec![archive])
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
    fn save_distribution_config(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        if self.shell.text_changed(cx) || self.shell.flow.changed(cx) || self.changed() {
            self.failed = Some(
                l.t(
                    "请先保存文件、工作流和场景编辑。",
                    "Save file, workflow and scene edits first.",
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
        self.distribution_job(
            w,
            cx,
            move |a| {
                let request = serde_json::from_value(params).map_err(invalid)?;
                let status = a.block_on(dist::distribution_save(&a.state, request))?;
                let images = art::read(
                    a,
                    &project,
                    &serde_json::to_value(&status.presentation).map_err(invalid)?,
                );
                Ok((project, status, images))
            },
            |s, (project, status, images), w, cx| {
                if s.shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|v| v.rel_path == project)
                {
                    s.shell.flow.clear(cx)
                }
                library(s).project = Some(Config::create(project, status, images, w, cx));
                s.saved = true
            },
        )
    }
    fn install_project_copy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| {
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
                            a.block_on(dist::distribution_install(&a.state, project, artifact))
                        },
                        move |s, result, cx| {
                            library(s).message = Some(format!(
                                "{}  {}",
                                l.t("已安装到", "Installed in"),
                                string(&result["directory"])
                            ));
                            s.inventory(cx)
                        },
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
        let mut top = row().flex_none().flex_wrap().child(ctl(
            "dist-projects",
            l.t("选择项目", "Choose project"),
            false,
            cx,
            |s, w, cx| s.go(Page::Projects, w, cx),
        ));
        let Some(d) = &self.shell.support.library.project else {
            return panel(p).child(top).child(muted(
                p,
                l.t(
                    "选择工作台项目后打开项目分发。",
                    "Select a workbench project to edit its distribution settings.",
                ),
            ));
        };
        let same = self
            .shell
            .project
            .selected
            .as_ref()
            .is_some_and(|v| v.rel_path == d.project);
        top = top
            .child(heading(d.project.clone()))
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
            .child(ctl(
                "dist-save",
                l.t("保存设置", "Save settings"),
                true,
                cx,
                |s, w, cx| s.save_distribution_config(w, cx),
            ));
        if same {
            top = top.child(ctl("dist-actions", "Actions", false, cx, |s, w, cx| {
                s.go(Page::Actions, w, cx)
            }))
        }
        if d.status.installable {
            top = top.child(ctl(
                "dist-install-project",
                l.t("安装构建产物…", "Install build…"),
                false,
                cx,
                |s, w, cx| s.install_project_copy(w, cx),
            ))
        }
        let mut form = scroll("dist-settings")
            .gap_3()
            .child(
                row()
                    .child(
                        Switch::new("dist-enabled")
                            .checked(d.enabled)
                            .disabled(busy)
                            .on_click(cx.listener(|s, v: &bool, _, cx| {
                                if !s.shell.working
                                    && let Some(project) = &mut library(s).project
                                {
                                    project.enabled = *v;
                                    cx.notify()
                                }
                            })),
                    )
                    .child(l.t("构建时生成 .scmod", "Create a .scmod when building")),
            )
            .child(input_block(l.t("版本", "Version"), &d.version, busy, p))
            .child(directory(
                l.t("部署目录", "Deployment directory"),
                "dist-deploy",
                &d.directory,
                busy,
                p,
                cx,
            ))
            .child(directory(
                l.t("存档目录", "Save directory"),
                "dist-saves",
                &d.saves,
                busy,
                p,
                cx,
            ));
        if d.status.requires_save_directory {
            form = form.child(muted(
                p,
                l.t(
                    "该构建包含存档，请在安装前设置存档目录。",
                    "Set the save directory before installing this build.",
                ),
            ))
        }
        if let Some(name) = &d.status.artifact {
            form = form.child(detail(p, l.t("最近构建", "Latest build"), name.clone()))
        }
        panel(p)
            .flex_1()
            .child(top)
            .child(form.child(d.art.view(true, p, busy, cx)))
    }
}
