//! Project detail routes share the source tree, saved build queue and distribution form.
use super::*;
use checks::State;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(in crate::ui::shell) enum Tab {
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
            Code => l.t("源文件", "Code"),
            Issues => l.t("问题", "Issues"),
            Develop => l.t("编辑", "Edit"),
            Actions => l.t("构建", "Build"),
            Settings => l.t("发布与安装", "Publish & install"),
            Capture => l.t("日志捕获", "Log Capture"),
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Overview => "ListChecks",
            Code => "CodeXml",
            Issues => "CircleDot",
            Develop => "Hammer",
            Actions => "Activity",
            Settings => "Settings",
            Capture => "Terminal",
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
    if failed.is_none() && error.is_empty() && job.status!=BuildJobStatus::Failed {
        return div();
    }
    let phase = failed
        .map(|e| e.stage.as_str())
        .or_else(|| error.strip_prefix('[')?.split_once(']').map(|v| v.0))
        .unwrap_or("project-preflight");
    let phase = stages::label(phase,p.language);
    stack()
        .flex_none()
        .gap_1()
        .px_3().py_2()
        .bg(Hsla::from(rgb(p.danger)).opacity(0.10))
        .rounded(px(4.))
        .border_l_2()
        .border_color(rgb(p.danger))
        .text_color(rgb(p.danger))
        .child(heading(format!(
            "{}  {phase}",
            p.language.t("构建失败", "Build failed")
        )))
        .child(div().child(feedback::message(error,p.language)))
}
impl Studio {
    pub(in crate::ui::shell) fn is_project_detail(&self, page: Page) -> bool {
        self.shell.project.selected.is_some()
            && match page {
                Page::Files | Page::Actions | Page::Develop => true,
                Page::Camera => self.shell.project.camera,
                Page::Editor => self.project_terrain || self.shell.project.canvas,
                _ => false,
            }
    }
    pub(in crate::ui::shell) fn repo_active(&self) -> bool {
        self.is_project_detail(self.shell.page)
    }
    pub(in crate::ui::shell) fn route_title(&self, page: Page, l: Locale) -> &'static str {
        if self.is_project_detail(page) {
            l.t("项目详情", "Project detail")
        } else {
            page.title(l)
        }
    }
    pub(in crate::ui::shell) fn repo_tab(&self) -> Tab {
        match self.shell.page {
            Page::Actions => Actions,
            Page::Develop | Page::Camera | Page::Editor => Develop,
            _ => self.shell.project.section,
        }
    }
    fn map_workspace_active(&self) -> bool {
        self.shell.project.kind_name == "map"
            && match self.shell.page {
                Page::Develop => self.shell.reading || self.shell.flow.cities.is_some(),
                Page::Editor => self.project_terrain,
                _ => false,
            }
    }
    pub(in crate::ui::shell) fn develop_project(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.map_workspace_active() {
            return;
        }
        if self.shell.project.canvas && self.changed() {
            self.go(Page::Editor, w, cx)
        } else if self.shell.project.camera {
            self.open_camera_project(w, cx)
        } else {
            self.go(Page::Develop, w, cx)
        }
    }
    pub(in crate::ui::shell) fn show_tab(
        &mut self,
        tab: Tab,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if tab == Develop && self.map_workspace_active()
            || self.shell.working && !self.shell.reading
            || !tabs(&self.shell.project).contains(&(tab, true))
        {
            return;
        }
        if self.shell.reading {
            self.shell.read_generation += 1;
            self.shell.reading = false;
            self.shell.working = false;
        }
        self.shell.analysis.picker = None;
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
    // CodeWorkbench.vue's shared ProjectActions slot. All six specialized
    // editors use the same saved project build, never a raw graph submission.
    pub(in crate::ui::shell) fn editor_actions(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let project = &self.shell.project;
        let files = project.entries.iter().filter(|d| d.kind == "file").count();
        let dirs = project.entries.len() - files;
        let busy = self.shell.working || self.busy;
        let button = |id: &'static str,
                      icon: &'static str,
                      label: &'static str,
                      enabled: bool,
                      act: fn(&mut Studio, &mut Window, &mut Context<Self>)| {
            row()
                .id(id)
                .debug_selector(move || id.into())
                .gap(px(5.))
                .px_2()
                .h(px(28.))
                .rounded(px(4.))
                .text_size(px(12.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface))
                .when(!enabled, |d| d.opacity(0.46))
                .when(enabled, |d| {
                    d.cursor_pointer().map(crate::ui::pressable)
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .on_click(cx.listener(move |s, _, w, cx| act(s, w, cx)))
                })
                .child(
                    Icon::default()
                        .path(format!("lucide/{icon}.svg"))
                        .size(px(13.)),
                )
                .child(label)
        };
        let mut actions = row()
            .flex_none()
            .flex_wrap()
            .justify_end()
            .gap_2()
            .when_some(project.origin.as_deref(), |d, origin| {
                d.child(muted(
                    p,
                    if origin == "openscp" {
                        l.t("OpenSCP 模组", "OpenSCP mod")
                    } else {
                        l.t("社区模组", "Community mod")
                    },
                ))
            })
            .child(button(
                "editor-build",
                "Hammer",
                l.t("构建", "Build"),
                !busy,
                |s, _, cx| s.build_project(cx),
            ))
            .child(button(
                "editor-install",
                "Download",
                l.t("安装", "Install"),
                !busy
                    && (self.distribution_installable(cx)
                        || project
                            .evidence
                            .distribution
                            .as_ref()
                            .is_some_and(|d| d.installable && d.artifact.is_some())),
                |s, w, cx| {
                    if s.distribution_installable(cx) {
                        s.install_project_copy(w, cx)
                    } else {
                        s.show_tab(Settings, w, cx)
                    }
                },
            ));
        if project.kind_name == "assets" {
            // The old slot was disabled until ModFlowWorkbench reported engineReady.
            // The standalone asset workbench never mounts that graph.
            actions = actions.child(
                row()
                    .gap(px(5.))
                    .h(px(28.))
                    .px_2()
                    .rounded(px(4.))
                    .opacity(0.46)
                    .bg(rgb(p.surface))
                    .border_1()
                    .border_color(rgb(p.line))
                    .text_size(px(12.))
                    .child(Icon::default().path("lucide/Play.svg").size(px(13.)))
                    .child(l.t("构建并启动", "Build and launch")),
            );
        }
        actions
            .child(muted(
                p,
                format!(
                    "{files} {} · {dirs} {}",
                    l.t("文件", "files"),
                    l.t("文件夹", "folders")
                ),
            ))
            .child(button(
                "editor-refresh",
                "RefreshCw",
                l.t("刷新", "Refresh"),
                !busy,
                |s, w, cx| {
                    if s.shell.page == Page::Camera {
                        s.open_camera_project(w, cx)
                    } else if s.shell.page == Page::Editor && s.project_terrain {
                        s.map_config_tab(false, cx)
                    } else {
                        s.discard_flow(w, cx)
                    }
                },
            ))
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
            .focus(|d| d.border_color(rgb(p.ring)))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.repo_key(&e.keystroke.key, w, cx) {
                    w.prevent_default();
                    cx.stop_propagation()
                }
            }))
            .flex_none()
            .flex_wrap()
            .gap(px(2.))
            .mt(px(8.))
            .border_b_1()
            .border_color(rgb(p.line));
        for (tab, enabled) in tabs(project) {
            let current = tab == active;
            bar = bar.child(
                row()
                    .id(tab.id())
                    .debug_selector(move || tab.id().into())
                    .flex_none()
                    .h(px(30.))
                    .gap(px(6.))
                    .px_3()
                    .text_size(px(13.))
                    .text_color(rgb(p.muted))
                    .child(
                        Icon::default()
                            .path(format!("lucide/{}.svg", tab.icon()))
                            .size(px(14.)),
                    )
                    .child(tab.name(l))
                    .when(current, |d| {
                        d.border_b_2()
                            .border_color(rgb(p.primary))
                            .text_color(rgb(p.ink))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!enabled, |d| d.opacity(0.45))
                    .when(enabled, |d| {
                        d.cursor_pointer().map(crate::ui::pressable)
                            .hover(move |s| s.text_color(rgb(p.ink)))
                            .on_click(cx.listener(move |s, _, w, cx| s.show_tab(tab, w, cx)))
                    }),
            );
        }
        let pill = |text: String, active: bool| {
            div()
                .flex_none()
                .text_size(px(12.))
                .line_height(px(17.))
                .px(px(9.))
                .py(px(2.))
                .rounded(gpui::px(2.))
                .border_1()
                .border_color(rgb(p.line))
                .text_color(rgb(p.muted))
                .when(active, |d| {
                    d.bg(rgba((p.primary << 8) | 46))
                        .border_color(rgba((p.primary << 8) | 102))
                        .text_color(rgb(p.primary))
                })
                .child(text)
        };
        stack()
            .gap(px(8.))
            .w_full()
            .flex_none()
            .child(
                row().child(
                    row()
                        .id("repo-back")
                        .debug_selector(|| "repo-back".into())
                        .cursor_pointer().map(crate::ui::pressable)
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .hover(move |d| d.text_color(rgb(p.primary)))
                        .child(Icon::default().path("lucide/ArrowLeft.svg").size(px(13.)))
                        .child(l.t("返回项目列表", "Back to projects"))
                        .on_click(cx.listener(|s, _, w, cx| s.go(Page::Projects, w, cx))),
                ),
            )
            .child(
                row()
                    .gap(px(8.))
                    .w_full()
                    .flex_none()
                    .child(Icon::default().path("lucide/BookOpen.svg").size(px(18.)))
                    .child(
                        heading(pr.name.clone())
                            .text_size(px(18.))
                            .line_height(px(25.))
                            .whitespace_nowrap()
                            .truncate()
                            .min_w_0(),
                    )
                    .child(pill(
                        projects::status(&pr.status, l).into(),
                        pr.status == "active",
                    ))
                    .child(pill(l.t("本地项目", "Local project").into(), false)),
            )
            .when_some(
                pr.description.clone().filter(|d| !d.is_empty()),
                |d, description| d.child(muted(p, description).max_w(px(720.)).text_size(px(13.))),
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
            Settings if pr.folder_exists => self.project_distribution_view(p, cx),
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
                if let Some(job) = project.jobs.iter().max_by_key(|j| j.submitted_at_ms) {
                    view = view.child(failure(job, p))
                }
                if let Some(job) = project.jobs.iter()
                    .filter(|j| j.result.is_some())
                    .max_by_key(|j| j.submitted_at_ms)
                {
                    let result = job.result.as_ref().unwrap();
                    let path = result["path"].as_str().unwrap_or_default();
                    view = view.child(
                        row()
                            .flex_none()
                            .child(muted(p, l.t("构建产物", "Build output")).flex_none())
                            .child(path_text(p, "capture-output", path))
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
            _ => self.project_overview(p, cx),
        }
    }
    fn project_overview(&self, p: Palette, cx: &Context<Self>) -> Div {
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
                    "overview-refresh",
                    l.t("刷新状态", "Refresh status"),
                    false,
                    cx,
                    |s, _, cx| s.refresh(cx),
                )),
        );
        let required: Vec<_> = evidence.checks.iter().filter(|c| !c.optional).collect();
        let ready = required.iter().filter(|c| c.state == State::Ready).count();
        let pending_fields: Vec<_> = required
            .iter()
            .filter(|c| matches!(c.state, State::Missing | State::Invalid))
            .map(|c| checks::label(c.key, l).0)
            .collect();
        let mut checks = panel(p).flex_none().p_3().gap_2().child(
            row().child(heading(l.t("构建配置检测","Build configuration")))
                .child(muted(p,format!("{} {ready} / {}",l.t("必填项已配置","Required items configured"),required.len())).flex_1())
                .child(ctl("check-config",l.t("重新检测","Check again"),false,cx,|s,_,cx|s.refresh(cx))))
            .child(muted(p,l.t("按已保存内容检测。点击路径进入对应页面，修改并保存后可重新检测。实际打包结果以构建记录为准。",
            "Checks use saved content. Follow a path to edit, save, then check again. See build history for packaging results.")));
        if !pending_fields.is_empty() {
            checks = checks.child(
                muted(
                    p,
                    format!(
                        "{} · {}",
                        l.t("待处理项", "Pending"),
                        pending_fields.join(" / ")
                    ),
                )
                .text_color(rgb(p.danger)),
            );
        }
        if self.shell.working && evidence.checks.is_empty() {
            pane = pane.child(muted(
                p,
                l.t("正在读取项目状态…", "Reading project status…"),
            ));
        }
        // ProjectOverview.vue uses a numbered row of authoring shortcuts above a two-column checklist.
        let mut steps = div()
            .flex()
            .items_start()
            .w_full()
            .gap_2()
            .flex_none()
            .py_2();
        let mut groups: Vec<(&str, Tab, Vec<Div>)> = Vec::new();
        let mut index = 0;
        let mut checklist = div().flex().flex_wrap().w_full().flex_none();
        let step_count = evidence
            .checks
            .iter()
            .filter(|c| !checks::label(c.key, l).1.is_empty() && c.key != "ground")
            .count();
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
                    if p.dark { 0x50dc64 } else { 0x005d43 },
                ),
                State::Invalid => (l.t("异常", "Invalid"), p.danger),
                State::Unknown => (l.t("未验证", "Not verified"), p.muted),
                State::Missing if c.optional => (l.t("未配置", "Not set"), p.muted),
                State::Missing => (l.t("缺失", "Missing"), p.danger),
            };
            let tag = if c.optional {
                l.t("可选", "Optional")
            } else {
                l.t("必需", "Required")
            };
            if !hint.is_empty() && c.key != "ground" {
                index += 1;
                steps = steps.child(
                    stack()
                        .id(("authoring-step", i))
                        .flex_1()
                        .gap_2()
                        .p_1()
                        .rounded(px(4.))
                        .cursor_pointer().map(crate::ui::pressable)
                        .hover(move |d| d.bg(rgb(p.hover)))
                        .child(
                            row()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(px(28.))
                                        .rounded(gpui::px(2.))
                                        .border_1()
                                        .border_color(rgb(p.line))
                                        .when(index == 1 || c.state == State::Ready, |d| {
                                            d.bg(rgb(p.primary)).text_color(rgb(0xffffff))
                                        })
                                        .child(index.to_string()),
                                )
                                .when(index < step_count, |d| {
                                    d.child(div().flex_1().h(px(2.)).bg(rgb(p.line)))
                                }),
                        )
                        .child(heading(label.clone()))
                        .child(muted(p, tag))
                        .child(muted(p, hint))
                        .on_click(cx.listener(move |s, _, w, cx| s.show_tab(target, w, cx))),
                );
            }
            let path = match c.key {
                "name" | "description" | "version" | "author" => l.t(
                    "编辑 → package.json → 基础配置",
                    "Edit → package.json → Basics",
                ),
                "assetModel" => l.t(
                    "编辑 → 主建筑 → 模型精度",
                    "Edit → Main building → Model detail",
                ),
                "assetAppearance" => {
                    l.t("编辑 → 主建筑 → 材质", "Edit → Main building → Materials")
                }
                "ground" => l.t(
                    "编辑 → 主建筑 → 地块地面",
                    "Edit → Main building → Lot ground",
                ),
                "assetBehavior" => l.t("编辑 → 主建筑 → 行为", "Edit → Main building → Behaviors"),
                "mapImages" | "thumb" | "loadingBackdrop" | "browseSellSheet" => l.t(
                    "编辑 → package.json → 地图图片",
                    "Edit → package.json → Map images",
                ),
                _ => target.name(l),
            };
            let mut item = stack().gap_1().child(
                row()
                    .child(div().child(label))
                    .child(muted(p, tag).flex_1())
                    .child(muted(p, status).text_color(rgb(color))),
            );
            if !c.detail.is_empty()
                && matches!(c.key, "assetModel" | "assetAppearance" | "cameraSource" | "filterSource")
                && c.detail.contains(['/', '\\'])
            {
                item = item.child(row().child(
                    path_text(p, ("project-check-path", i), &c.detail).text_color(rgb(p.muted)),
                ));
            } else if !c.detail.is_empty() {
                item = item.child(muted(p, c.detail.clone()));
            } else if !hint.is_empty() {
                item = item.child(muted(p, hint));
            }
            if let Some((_, _, items)) = groups
                .last_mut()
                .filter(|(prior, _, _)| *prior == path && path != target.name(l))
            {
                items.push(item);
            } else {
                groups.push((path, target, vec![item]));
            }
        }
        for (i, (path, target, items)) in groups.into_iter().enumerate() {
            checklist = checklist.child(
                stack()
                    .id(("config-check", i))
                    .flex_1()
                    .min_w(px(350.))
                    .gap_1()
                    .py_2()
                    .mx_2()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .cursor_pointer().map(crate::ui::pressable)
                    .hover(move |v| v.bg(rgb(p.hover)))
                    .child(muted(p, format!("{path}  ↗")).text_color(rgb(p.primary)))
                    .children(items)
                    .on_click(cx.listener(move |s, _, w, cx| s.show_tab(target, w, cx))),
            );
        }
        pane=pane.child(steps).child(muted(p,l.t("这里显示已保存项目的构建与分发状态。编辑器中尚未保存的修改不包含在内。","Build and distribution status reflect the saved project. Unsaved edits are excluded."))).child(checks.child(checklist));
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
        stack().flex_1().w_full().max_w(px(1360.))
            .when_some(job, |d, job| d.child(failure(job,p)))
            .children(evidence.errors.iter().map(|e| feedback::banner(p,e)))
            .child(pane)
    }
}
