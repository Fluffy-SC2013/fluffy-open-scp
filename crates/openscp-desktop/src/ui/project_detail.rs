//! Project detail routes share the file editor, saved build queue and distribution form.
use super::*;
use checks::State;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    Overview,
    Code,
    Issues,
    Develop,
    Actions,
    Settings,
    Capture,
}
use Tab::*;
impl Tab {
    fn name(self, l: Locale) -> &'static str {
        match self {
            Overview => l.t("概览", "Overview"),
            Code => l.t("文件", "Code"),
            Issues => l.t("问题", "Issues"),
            Develop => l.t("编辑", "Edit"),
            Actions => l.t("构建", "Build"),
            Settings => l.t("发布与安装", "Publish & install"),
            Capture => l.t("运行日志", "Runtime logs"),
        }
    }
    fn id(self) -> &'static str {
        match self {
            Overview => "repo-overview",
            Code => "repo-code",
            Issues => "repo-issues",
            Develop => "repo-develop",
            Actions => "repo-actions",
            Settings => "repo-settings",
            Capture => "repo-capture",
        }
    }
}
fn tabs(pr: &Project) -> Vec<(Tab, bool)> {
    let ready = pr
        .selected
        .as_ref()
        .is_some_and(|p| p.folder_exists && p.folder_path.is_some());
    [Overview, Code, Issues, Develop, Actions, Settings, Capture]
        .into_iter()
        .filter(|t| *t != Capture || pr.evidence.capture)
        .map(|t| {
            (
                t,
                match t {
                    Issues => false,
                    Develop | Actions | Capture => ready,
                    _ => true,
                },
            )
        })
        .collect()
}
pub(super) fn failure(job: &BuildJob, p: Palette) -> Div {
    let failed = job
        .events
        .iter()
        .rev()
        .find(|e| matches!(e.kind, StageEventKind::Failed));
    let error = job
        .error
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| failed.and_then(|e| e.detail.as_str()))
        .unwrap_or_default();
    if failed.is_none() && error.is_empty() {
        return div();
    }
    let phase = failed
        .map(|e| e.stage.as_str())
        .or_else(|| error.strip_prefix('[')?.split_once(']').map(|v| v.0))
        .unwrap_or_default();
    stack()
        .flex_none()
        .gap_1()
        .pl_2()
        .border_l_2()
        .border_color(rgb(p.danger))
        .text_color(rgb(p.danger))
        .child(heading(format!(
            "{}  {phase}",
            p.language.t("构建失败", "Build failed")
        )))
        .child(div().font_family("Consolas").child(error.to_owned()))
}
impl Studio {
    pub(in crate::ui::shell) fn repo_active(&self) -> bool {
        self.shell.project.selected.is_some()
            && (matches!(
                self.shell.page,
                Page::Files | Page::Actions | Page::Workflow
            ) || self.shell.page == Page::Camera && self.shell.project.camera)
    }
    fn repo_tab(&self) -> Tab {
        match self.shell.page {
            Page::Actions => Actions,
            Page::Workflow | Page::Camera => Develop,
            _ => self.shell.project.section,
        }
    }
    pub(in crate::ui::shell) fn develop_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.project.camera {
            self.open_camera_project(w, cx)
        } else {
            self.go(Page::Workflow, w, cx)
        }
    }
    fn show_tab(&mut self, tab: Tab, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working && !self.shell.reading
            || !tabs(&self.shell.project).contains(&(tab, true))
        {
            return;
        }
        if self.shell.reading {
            self.shell.read_generation += 1;
            self.shell.reading = false;
            self.shell.working = false;
        }
        match tab {
            Issues => {}
            Actions => self.go(Page::Actions, w, cx),
            Develop => self.develop_project(w, cx),
            Settings => {
                self.shell.project.section = tab;
                self.focus.focus(w);
                self.navigate(Page::Files, cx);
                if self
                    .shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|pr| pr.folder_exists)
                {
                    self.load_distribution_config(false, w, cx)
                }
            }
            _ => {
                self.shell.project.section = tab;
                self.go(Page::Files, w, cx)
            }
        }
    }
    pub(in crate::ui::shell) fn repo_header(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let project = &self.shell.project;
        let Some(pr) = project.selected.as_ref() else {
            return div();
        };
        let active = self.repo_tab();
        let mut bar = row()
            .id("repo-tabs")
            .focusable()
            .tab_index(0)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.repo_key(&e.keystroke.key, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }))
            .flex_none()
            .overflow_x_scroll()
            .gap_1()
            .h(px(34.))
            .border_b_1()
            .border_color(rgb(p.line));
        for (tab, enabled) in tabs(project) {
            let current = tab == active;
            bar = bar.child(
                row()
                    .id(tab.id())
                    .debug_selector(move || tab.id().into())
                    .flex_none()
                    .h_full()
                    .px_3()
                    .child(tab.name(l))
                    .when(current, |d| {
                        d.border_b_2()
                            .border_color(rgb(p.brand))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!enabled, |d| d.opacity(0.45))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .hover(move |s| s.bg(rgb(p.hover)))
                            .on_click(cx.listener(move |s, _, w, cx| s.show_tab(tab, w, cx)))
                    }),
            );
        }
        stack()
            .gap_1()
            .flex_none()
            .child(
                row()
                    .flex_none()
                    .child(
                        ctl(
                            "repo-back",
                            l.t("返回项目列表", "Back to projects"),
                            false,
                            cx,
                            |s, w, cx| s.go(Page::Projects, w, cx),
                        )
                        .debug_selector(|| "repo-back".into()),
                    )
                    .child(Icon::new(IconName::FolderOpen).size(px(17.)))
                    .child(heading(pr.name.clone()).truncate().min_w_0())
                    .child(projects::badge(
                        projects::status(&pr.status, l).to_owned(),
                        p.brand,
                    ))
                    .child(projects::badge(l.t("私有", "Private").into(), p.muted)),
            )
            .child(bar)
    }
    pub(in crate::ui::shell) fn repo_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.repo_active() {
            return false;
        }
        let list: Vec<_> = tabs(&self.shell.project)
            .into_iter()
            .filter_map(|(tab, on)| on.then_some(tab))
            .collect();
        let Some(i) = list.iter().position(|t| *t == self.repo_tab()) else {
            return false;
        };
        let len = list.len();
        let to = match key {
            "home" => 0,
            "end" => len - 1,
            "left" => (i + len - 1) % len,
            "right" => (i + 1) % len,
            _ => return false,
        };
        self.show_tab(list[to], w, cx);
        true
    }
    pub(in crate::ui::shell) fn repo_body(
        &self,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = p.language;
        let project = &self.shell.project;
        let Some(pr) = &project.selected else {
            return panel(p).child(ctl(
                "to-projects",
                Page::Projects.title(l),
                true,
                cx,
                |s, w, cx| s.go(Page::Projects, w, cx),
            ));
        };
        match project.section {
            Settings => {
                let edit = pr.clone();
                stack()
                    .flex_1()
                    .gap_2()
                    .child(
                        row()
                            .flex_none()
                            .flex_wrap()
                            .child(
                                muted(
                                    p,
                                    pr.folder_path
                                        .clone()
                                        .unwrap_or_else(|| pr.rel_path.clone()),
                                )
                                .flex_1()
                                .truncate(),
                            )
                            .child(ctl(
                                "repo-edit",
                                l.t("编辑项目", "Edit project"),
                                false,
                                cx,
                                move |s, w, cx| {
                                    s.navigate(Page::Projects, cx);
                                    s.start_project_form(Some(edit.clone()), w, cx)
                                },
                            ))
                            .child(
                                ctl(
                                    "remove-project",
                                    l.t("删除项目", "Delete project"),
                                    false,
                                    cx,
                                    |s, w, cx| s.remove_selected_project(w, cx),
                                )
                                .text_color(rgb(p.danger)),
                            ),
                    )
                    .when(pr.folder_exists, |d| {
                        d.child(self.project_distribution_view(p, cx))
                    })
            }
            _ if !pr.folder_exists => panel(p).child(muted(
                p,
                l.t(
                    "项目文件夹不可用，请在项目设置中检查位置。",
                    "The project folder is unavailable. Check its location in project settings.",
                ),
            )),
            Code => self.library_view(p, w, cx),
            Capture => {
                let mut view = stack().flex_1().gap_2();
                if let Some(job) = project.jobs.first() {
                    view = view.child(failure(job, p))
                }
                if let Some(job) = project.jobs.iter().find(|j| j.result.is_some()) {
                    let result = job.result.as_ref().unwrap();
                    let path = result["path"].as_str().unwrap_or_default().to_owned();
                    view = view.child(
                        row()
                            .flex_none()
                            .child(muted(p, l.t("构建产物", "Build output")))
                            .child(div().flex_1().truncate().child(path))
                            .child(ctl(
                                "capture-jobs",
                                l.t("查看构建", "View builds"),
                                false,
                                cx,
                                |s, w, cx| s.show_tab(Actions, w, cx),
                            )),
                    );
                }
                view.child(muted(
                    p,
                    l.t(
                        "下方列出已保存的游戏事件或导入的日志。请按资源编号筛选。",
                        "Saved game events or imported logs appear below. Filter by resource ID.",
                    ),
                ))
                .child(self.capture_filters(p, cx))
                .child(self.logs_view(p, cx))
            }
            _ => self.workflow_overview(p, cx),
        }
    }
    fn workflow_overview(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let pr = &self.shell.project;
        let evidence = &pr.evidence;
        let kind = pr.kind_name.as_str();
        let title = if TASKS.contains(&kind) {
            task_text(kind, l).0
        } else {
            l.t("通用项目", "General project")
        };
        let job = pr.jobs.iter().max_by_key(|j| j.submitted_at_ms);
        let pending = job.is_some_and(|j| !matches!(j.status, BuildJobStatus::Finished));
        let build = match job.map(|j| &j.status) {
            None => l.t("尚无产物", "No output yet"),
            Some(BuildJobStatus::Failed) => l.t("最近构建失败", "Latest build failed"),
            Some(BuildJobStatus::Finished) => l.t("最近构建通过", "Latest build passed"),
            Some(BuildJobStatus::Running) => l.t("正在构建", "Building"),
            Some(BuildJobStatus::Queued) => l.t("等待构建", "Build queued"),
        };
        let dist = evidence.distribution.as_ref();
        let (install, publish) = match dist {
            None => (l.t("尚未读取", "Not read yet"), false),
            Some(v) if !v.enabled => (l.t("未生成 SCMOD", "SCMOD disabled"), false),
            Some(_) if pending => (l.t("需要检查", "Review required"), false),
            Some(v) if v.artifact.is_none() => (l.t("尚无产物", "No output yet"), false),
            Some(v) if v.requires_save_directory && v.save_directory.is_empty() => {
                (l.t("需选择存档 Games", "Save Games folder needed"), true)
            }
            Some(v) if v.installable => (l.t("有可安装包", "Installable archive available"), true),
            Some(_) => (l.t("需要检查", "Review required"), false),
        };
        let primary = if pending {
            Actions
        } else if publish {
            Settings
        } else {
            Develop
        };
        let mut pane = scroll("project-guidance").gap_3().min_h_0().child(
            row()
                .flex_none()
                .child(
                    stack()
                        .flex_1()
                        .child(heading(l.t("接下来做什么", "What to do next")))
                        .child(muted(
                            p,
                            format!("{} · {title}", l.t("创作任务", "Creative task")),
                        )),
                )
                .child(ctl(
                    "workflow-refresh",
                    l.t("刷新状态", "Refresh status"),
                    false,
                    cx,
                    |s, _, cx| s.refresh(cx),
                )),
        );
        let required: Vec<_> = evidence.checks.iter().filter(|c| !c.optional).collect();
        let ready = required.iter().filter(|c| c.state == State::Ready).count();
        let mut checks = panel(p).flex_none().p_3().gap_1().child(
            row()
                .child(heading(l.t("构建配置检测", "Build configuration")).flex_1())
                .child(muted(
                    p,
                    format!(
                        "{}  {ready} / {}",
                        l.t("必填项已配置", "Required items configured"),
                        required.len()
                    ),
                ))
                .child(ctl(
                    "check-config",
                    l.t("重新检测", "Check again"),
                    false,
                    cx,
                    |s, _, cx| s.refresh(cx),
                )),
        );
        if self.shell.working {
            pane = pane.child(muted(
                p,
                l.t("正在读取项目状态…", "Reading project status…"),
            ));
        }
        let mut steps = row()
            .id("authoring-steps")
            .gap_2()
            .flex_none()
            .overflow_x_scroll();
        let mut index = 0;
        for (i, c) in evidence.checks.iter().enumerate() {
            let (label, hint) = checks::label(c.key, l);
            let target = if c.key == "publication" {
                Settings
            } else {
                Develop
            };
            let (status, color) = match c.state {
                State::Ready => (
                    l.t("已配置", "Configured"),
                    if p.dark { 0x4ed575 } else { 0x168142 },
                ),
                State::Invalid => (l.t("异常", "Invalid"), p.danger),
                State::Unknown => (l.t("未验证", "Not verified"), p.muted),
                State::Missing if c.optional => (l.t("未配置", "Not set"), p.muted),
                State::Missing => (l.t("缺失", "Missing"), p.danger),
            };
            if !hint.is_empty() && c.key != "ground" {
                index += 1;
                let tag = if c.optional {
                    l.t("可选", "Optional")
                } else {
                    l.t("必需", "Required")
                };
                steps = steps.child(
                    stack()
                        .id(("authoring-step", i))
                        .w(px(200.))
                        .flex_none()
                        .p_2()
                        .gap_1()
                        .rounded(px(4.))
                        .bg(rgb(p.surface))
                        .border_1()
                        .border_color(rgb(p.line))
                        .child(heading(format!("{index}  {label}")))
                        .child(muted(p, format!("{tag}  ·  {status}")).text_color(rgb(color)))
                        .child(muted(p, hint))
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .on_click(cx.listener(move |s, _, w, cx| s.show_tab(target, w, cx))),
                );
            }
            checks = checks.child(
                row()
                    .id(("config-check", i))
                    .min_h(px(27.))
                    .flex_none()
                    .gap_2()
                    .px_1()
                    .cursor_pointer()
                    .hover(move |v| v.bg(rgb(p.hover)))
                    .on_click(cx.listener(move |s, _, w, cx| s.show_tab(target, w, cx)))
                    .child(muted(p, target.name(l)).w(px(108.)))
                    .child(div().flex_1().child(label))
                    .when(!c.detail.is_empty(), |d| {
                        d.child(muted(p, c.detail.clone()).flex_1())
                    })
                    .child(muted(p, status).text_color(rgb(color))),
            );
        }
        pane=pane.child(steps).child(muted(p,l.t("以下状态来自已保存的项目，不包含编辑器中尚未保存的修改。","These states describe the saved project. Unsaved editor changes are not included."))).child(checks);
        for e in &evidence.errors {
            pane = pane.child(muted(p, e.clone()).text_color(rgb(p.danger)))
        }
        for (tab, label, state, link) in [
            (
                Develop,
                l.t("内容编辑", "Edit content"),
                l.t("可继续创作", "Continue creating"),
                l.t("编辑内容", "Edit content"),
            ),
            (
                Actions,
                l.t("构建检查", "Build checks"),
                build,
                l.t("查看构建", "View builds"),
            ),
            (
                Settings,
                l.t("发布与本机试装", "Publish & test locally"),
                install,
                l.t("发布与安装", "Publish & install"),
            ),
        ] {
            pane = pane.child(
                row()
                    .flex_none()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(heading(label).w(px(200.)))
                    .child(muted(p, state).flex_1())
                    .child(ctl(
                        SharedString::from(format!("go-{}", tab.id())),
                        link,
                        tab == primary,
                        cx,
                        move |s, w, cx| s.show_tab(tab, w, cx),
                    )),
            );
        }
        if let Some(job) = job {
            pane = pane.child(failure(job, p))
        }
        stack().flex_1().child(pane)
    }
}
