//! Shared implementation of BuildActionsPanel.vue. The queue remains the
//! source of truth. Selection and disclosure belong to a single panel.
use super::*;
use gpui_component::{Sizable, spinner::Spinner};
use serde_json::Value;

#[derive(Clone, Default)]
pub(super) struct Panel {
    pub(super) selected: Option<String>,
    pub(super) stage: Option<String>,
    step_log: bool,
    raw_error: bool,
    exported: Option<String>,
    export_error: Option<String>,
    schema: Option<String>,
    logic: Option<Value>,
    error: Option<String>,
}

impl Panel {
    pub(super) fn submitted(jobs: &[BuildJob], result: &Result<Value, CommandError>) -> Self {
        match result {
            Ok(doc) => Self {
                selected: doc["jobId"]
                    .as_str()
                    .or_else(|| doc["id"].as_str())
                    .map(str::to_owned),
                schema: doc["schema"].as_str().map(str::to_owned),
                logic: doc["logic"].as_object().map(|_| doc["logic"].clone()),
                ..Self::default()
            },
            Err(e) => {
                let failed = jobs
                    .iter()
                    .rev()
                    .find(|job| {
                        matches!(job.status, BuildJobStatus::Failed)
                            && job.error.as_deref() == Some(e.message.as_str())
                    })
                    .or_else(|| {
                        jobs.last()
                            .filter(|job| matches!(job.status, BuildJobStatus::Failed))
                    });
                Self {
                    selected: failed.map(|job| job.id.clone()),
                    stage: failed
                        .and_then(|job| {
                            job.events
                                .iter()
                                .rev()
                                .find(|e| matches!(e.kind, StageEventKind::Failed))
                        })
                        .map(|e| e.stage.clone()),
                    error: Some(e.message.clone()),
                    ..Self::default()
                }
            }
        }
    }
    pub(super) fn retain(&mut self, jobs: &[BuildJob]) {
        if self
            .selected
            .as_ref()
            .is_some_and(|id| !jobs.iter().any(|job| job.id == *id))
        {
            *self = Self::default();
        }
    }
    fn toggle_job(&mut self, id: &str) {
        self.selected = (self.selected.as_deref() != Some(id)).then(|| id.to_owned());
        self.stage = None;
        self.step_log = false;
        self.raw_error = false;
        self.exported = None;
        self.export_error = None;
    }
    fn toggle_stage(&mut self, stage: &str) {
        self.stage = (self.stage.as_deref() != Some(stage)).then(|| stage.to_owned());
        self.step_log = false;
    }
    fn summary(&self, p: Palette) -> Option<Div> {
        let l = p.language;
        let mut body = panel(p).p_2().gap_1().flex_none();
        if let Some(logic) = &self.logic {
            let flag = |name: &str| if logic[name] == true { "✓" } else { "—" };
            let (menu, labor, n) = (
                flag("menu"),
                flag("labor"),
                logic["behaviors"].as_u64().unwrap_or_default(),
            );
            body = body.child(muted(
                p,
                if l.0 {
                    format!("Logic: menu {menu} · jobs {labor} · behavior nodes {n}")
                } else {
                    format!("逻辑编排：菜单 {menu} · 岗位 {labor} · 行为节点 {n}")
                },
            ));
            for warning in logic["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                body = body.child(muted(p, warning.to_owned()).text_color(rgb(if p.dark {
                    0xf3bd55
                } else {
                    0x965708
                })));
            }
        }
        self.logic.is_some().then_some(body)
    }
}
impl Project {
    fn build_ui(&self, home: bool) -> &Panel {
        if home {
            &self.catalog.actions
        } else {
            &self.actions
        }
    }
    fn build_ui_mut(&mut self, home: bool) -> &mut Panel {
        if home {
            &mut self.catalog.actions
        } else {
            &mut self.actions
        }
    }
}
fn date(ms: u64, l: Locale) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format(if l.0 {
                    "%-m/%-d/%Y, %-I:%M:%S %p"
                } else {
                    "%Y/%-m/%-d %H:%M:%S"
                })
                .to_string()
        })
        .unwrap_or_else(|| "—".to_owned())
}
fn elapsed(job: &BuildJob, now: u64) -> u64 {
    job.duration_ms.unwrap_or_else(|| {
        job.finished_at_ms
            .unwrap_or(now)
            .saturating_sub(job.started_at_ms.unwrap_or(job.submitted_at_ms))
    })
}
const LOADER: &str = "lucide/LoaderCircle.svg";

// The button, job row and step row each scope Spinner's animation to their own ID.
fn build_icon(path: &'static str, size: f32, color: u32) -> AnyElement {
    let icon = Icon::default().path(path).text_color(rgb(color));
    if path == LOADER {
        Spinner::new()
            .icon(icon)
            .with_size(px(size))
            .into_any_element()
    } else {
        icon.size(px(size)).into_any_element()
    }
}

fn step_icon(status: BuildJobStatus, event: &StageEventKind, p: Palette) -> (&'static str, u32) {
    match event {
        StageEventKind::Started if status == BuildJobStatus::Running => (LOADER, p.primary),
        // An interrupted job may have no final event for its last step.
        StageEventKind::Started => ("lucide/Circle.svg", p.muted),
        StageEventKind::Finished => ("lucide/Check.svg", p.ink),
        StageEventKind::Failed => ("lucide/X.svg", p.danger),
    }
}

fn status(job: &BuildJob, p: Palette) -> (&'static str, &'static str, u32) {
    let l = p.language;
    match job.status {
        BuildJobStatus::Queued => (l.t("排队中", "Queued"), "lucide/Clock.svg", p.muted),
        BuildJobStatus::Running => (l.t("构建中", "Running"), LOADER, p.brand),
        BuildJobStatus::Finished => (
            l.t("已完成", "Finished"),
            "lucide/Check.svg",
            if p.dark { 0x2bdd99 } else { 0x078055 },
        ),
        BuildJobStatus::Failed => (l.t("失败", "Failed"), "lucide/X.svg", p.danger),
    }
}
fn export_failure(l: Locale, code: &str) -> String {
    let detail = match code {
        "PANEL_RUNTIME_PATCH_IDENTITY" => l.t("面板补丁的名称、归属或版本无效。", "The panel patch name, owner, or generation is invalid."),
        "PANEL_RUNTIME_COMPOSITION_CONFLICT" => l.t("多个面板补丁争用同一视图槽位，无法组合共享运行时。", "Multiple panel patches claim the same view slot. The shared runtime cannot be composed."),
        "PANEL_RUNTIME_PATCH_DEPENDENCY" => l.t("面板补丁缺少前置能力，或加载顺序不正确。", "A panel patch dependency is missing or ordered incorrectly."),
        "PANEL_RUNTIME_CONTRACT" => l.t("共享面板运行时的兼容清单或内容校验失败。", "The shared panel runtime manifest or content verification failed."),
        "PANEL_RUNTIME_CAPABILITY" => l.t("已安装的共享面板运行时缺少此建筑需要的兼容能力。", "The installed shared panel runtime lacks a capability required by this building."),
        "PANEL_RUNTIME_SOURCE" => l.t("共享面板运行时与本机原版脚本不匹配。", "The shared panel runtime does not match the local stock game script."),
        "PANEL_EXPORT_OUTSIDE_GAME" => l.t("导出保存位置必须在SimCityData 所在的游戏文件夹之外；SimCityData 是读取来源。请重新选择导出文件夹。", "The export destination must be outside the game installation; SimCityData is the source. Choose another export folder."),
        "PANEL_RUNTIME_EXPORT_CONFLICT" => l.t("导出文件名已被其他文件占用。请选择另一个文件夹。", "The export filename is already in use. Choose another folder."),
        detail => detail,
    };
    l.t("无法导出共享 Uni Panel。{detail}", "Could not export shared Uni Panel. {detail}").replace("{detail}", detail)
}

fn needs_runtime(result: &Value) -> bool {
    result["requiresPanelRuntime"] == true
        || result["panelRuntime"].as_str().is_some_and(|v| !v.trim().is_empty())
}

fn summary(result: &Value, l: Locale) -> String {
    let hash = result["sha256"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(12)
        .collect::<String>();
    let count = result["resourceCount"]
        .as_u64()
        .map(|n| n.to_string())
        .unwrap_or_else(|| "—".to_owned());
    format!("{}: {count} · SHA-256 {hash}…", l.t("资源数", "Resources"))
}
fn output_paths(job: &BuildJob) -> Vec<String> {
    let mut outputs = Vec::new();
    if let Some(result) = &job.result {
        for value in [&result["distribution"]["path"], &result["path"]] {
            if let Some(path) = value.as_str().and_then(stages::artifact)
                && !outputs.contains(&path)
            {
                outputs.push(path);
            }
        }
    }
    outputs
}
fn log_text(data: &Value) -> String {
    match data {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        _ => format!("{data:#}"),
    }
}
impl Studio {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn studio_expand_run(&mut self, i: usize) {
        let pr = &mut self.shell.project;
        pr.actions.toggle_job(&pr.jobs[i].id);
    }

    pub(in crate::ui::shell) fn actions_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(pr) = &self.shell.project.selected else {
            return stack();
        };
        self.build_actions_panel(pr, false, p, cx)
    }

    // Both BuildActionsCard and the project Actions tab use BuildActionsPanel.vue.
    pub(super) fn build_actions_panel(
        &self,
        pr: &ModProjectView,
        home: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.language;
        let project = &self.shell.project;
        let (kind, count) = if home {
            (&project.catalog.build_kind, project.catalog.jobs.len())
        } else {
            (&project.kind_name, project.jobs.len())
        };
        let (hint, caption) = match kind.as_str() {
            "camera" => (
                l.t("使用已保存的摄像机曲线、景深和动态模糊设置构建镜头包。", "Build the saved camera curves, depth of field and motion blur settings."),
                l.t("打包摄像机资源并回读验证","Package and verify camera resources")),
            "picture_filter" => (
                l.t("构建已保存的滤镜集合，生成 LUT、菜单档位和中英文词条。", "Build the saved collection into LUTs, menu presets and Chinese/English entries."),
                l.t("滤镜与菜单打包","Compile filters and menu")),
            "road" => (
                l.t("按已保存的横断面和菜单设置构建道路资源包。","Build a road package from the saved cross-section and menu settings."),
                l.t("构建道路资源包","Compile road package")),
            "map" => (
                l.t("地图仅支持 8K 单城。请在 package.json → 基础配置填写作者，保存地形并绘制至少一条含两个控制点的高速公路。",
                    "Only 8K single-city maps are supported. Enter the author in package.json → General, save terrain and draw a highway with at least two points."),
                l.t("编译已保存的地图并校验产物","Build and verify the saved map")),
            "map_resources" => (
                l.t("将已保存的资源格和风向修改写入地图包或城市存档副本。","Apply saved resource and wind edits to a map package or city save copy."),
                l.t("写入资源格","Edit resource cells")),
            _ => (
                l.t("根据已保存的场景和行为配置构建项目。","Build the project from its saved scene and behavior configuration."),
                l.t("使用已保存的场景和行为","Saved scene and behaviors")),
        };
        let state = project.build_ui(home);
        let busy = self.shell.working;
        let hint = match state.schema.as_deref().filter(|s| !s.starts_with('<') && !s.is_empty()) {
            Some(path) => row()
                .child(muted(p, l.t("使用", "Using")).flex_none())
                .child(path_text(p, "build-schema", path).text_color(rgb(p.muted))),
            None => muted(p, hint),
        };
        let target = pr.clone();
        let build = row()
            .id(if home { "studio-build" } else { "build" })
            .debug_selector(move || {
                (if home {
                    "studio-build"
                } else {
                    "build-saved-project"
                })
                .into()
            })
            .flex_none()
            .gap_2()
            .px_3()
            .py_2()
            .bg(rgb(p.primary))
            .text_color(rgb(0xffffff))
            .rounded(px(4.))
            .cursor_pointer().map(crate::ui::pressable)
            .hover(move |d| d.bg(rgb(p.brand)))
            .on_click(cx.listener(move |s, _, _, cx| {
                if s.shell.working {
                    return;
                }
                if home {
                    s.build_saved_project(target.clone(), true, cx)
                } else {
                    s.build_project(cx)
                }
            }))
            .child(
                row()
                    .rounded(px(4.))
                    .p_2()
                    .bg(rgba(0xffffff24))
                    .child(build_icon(
                        if busy { LOADER } else { "lucide/Hammer.svg" },
                        16.,
                        0xffffff,
                    )),
            )
            .child(
                stack()
                    .child(heading(if busy {
                        l.t("入队中…", "Queueing…")
                    } else {
                        l.t("构建项目", "Build project")
                    }))
                    .child(div().text_size(px(12.)).child(caption)),
            );
        let body = stack()
            .flex_none()
            .gap_3()
            .pt_1()
            .pb_2()
            .px(px(2.))
            .child(
                row()
                    .flex_wrap()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded(px(4.))
                    .flex_none()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(if p.dark { 0x192641 } else { p.surface }))
                    .child(
                        stack()
                            .min_w(px(224.))
                            .flex_1()
                            .gap_1()
                            .child(
                                muted(p, l.t("生产构建", "Production build"))
                                    .text_color(rgb(p.primary))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(hint),
                    )
                    .child(build.when(busy, |v| v.opacity(0.65))),
            )
            .when(
                !home && kind == "assets" && !project.scene_issues.is_empty(),
                |body| {
                    body.child(scene::render(
                        &project.scene_issues,
                        p,
                        cx,
                        |s, issue, w, cx| {
                            s.shell.project.scene_focus = Some(issue);
                            s.show_tab(repo::Tab::Develop, w, cx)
                        },
                        None,
                    ))
                },
            )
            .when_some(state.summary(p), |v, summary| v.child(summary))
            .child(
                row()
                    .flex_none()
                    .child(
                        muted(p, l.t("构建任务", "Build jobs")).font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        muted(p, count.to_string())
                            .rounded(gpui::px(2.))
                            .px_2()
                            .bg(rgb(p.surface))
                            .border_1()
                            .border_color(rgb(p.line)),
                    ),
            )
            .when(count == 0, |d| {
                d.child(
                    stack()
                        .h(px(96.))
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .bg(rgb(p.surface))
                        .rounded(px(4.))
                        .child(
                            div()
                                .p_2()
                                .rounded(gpui::px(2.))
                                .border_1()
                                .border_color(rgb(p.line))
                                .text_color(rgb(p.muted))
                                .child(Icon::default().path("lucide/ListTodo.svg").size(px(17.))),
                        )
                        .child(muted(p, l.t("暂无构建任务", "No build jobs yet"))),
                )
            })
            .when(count > 0, |d| d.child(self.job_history(pr, home, p, cx)));
        let jobs = if home { &project.catalog.jobs } else { &project.jobs };
        let latest=jobs.iter().max_by_key(|job| job.submitted_at_ms);
        let mut host=stack().w_full().max_w(px(1360.));
        if let Some(job)=latest.filter(|j| j.status==BuildJobStatus::Failed || j.error.is_some()) {
            host=host.child(repo::failure(job,p));
        } else if let Some(msg)=state.error.as_deref() {
            host=host.child(feedback::banner(p,msg));
        }
        if home {
            host.flex_none().child(body)
        } else {
            host.flex_1().child(scroll("build-actions").child(body))
        }
    }

    fn reveal_artifact(&mut self, project: String, outputs: Vec<String>, cx: &mut Context<Self>) {
        self.service(cx,move|a|{
            for path in outputs{
                let request=CodeExplorerRequest{project:project.clone(),relative_path:Some(path)};
                if a.block_on(code_open_in_explorer(&a.state,request)).is_ok(){return Ok(true)}
            }
            Ok(false)
        },|s,found,_|{
            if !found{s.failed=Some(s.language.t("无法打开这次构建的产物。请检查项目目录，若产物已被清理，请重新构建。","The build output is unavailable. Check the project folder or rebuild if the files were removed.").to_owned())}
        })
    }
    fn job_history(&self, pr: &ModProjectView, home: bool, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let project = &self.shell.project;
        let jobs = if home {
            &project.catalog.jobs
        } else {
            &project.jobs
        };
        // A new build clears the previous outputs before it can fail.
        // Pick the newest submission first, even when it has no result.
        let latest = jobs
            .iter()
            .enumerate()
            .max_by_key(|(_, job)| job.submitted_at_ms)
            .map(|(i, _)| i);
        let ui = project.build_ui(home);
        let now = chrono::Utc::now().timestamp_millis().max(0) as u64;
        let mut list = stack().flex_none().gap_2();
        for (i, job) in jobs.iter().enumerate() {
            let (caption, path, color) = status(job, p);
            let selected = ui.selected.as_ref() == Some(&job.id);
            let can_reveal = latest == Some(i) && job.status == BuildJobStatus::Finished;
            let id = job.id.clone();
            let title = job
                .label
                .as_ref()
                .filter(|v| !v.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| id.clone());
            let tint = Hsla::from(rgb(color)).opacity(0.15);
            let head = row()
                .flex_none()
                .min_h(px(56.))
                .pr_2()
                .bg(rgb(if selected {
                    if p.dark { 0x172c51 } else { p.active }
                } else if p.dark {
                    0x192641
                } else {
                    p.surface
                }))
                .hover(move |v| v.bg(rgb(if selected { p.active } else { p.hover })))
                .child(
                    row()
                        .id(("build-run", i))
                        .debug_selector(move || format!("studio-job-{i}"))
                        .cursor_pointer().map(crate::ui::pressable)
                        .gap_3()
                        .px_3()
                        .py_2()
                        .min_w_0()
                        .flex_1()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.shell.project.build_ui_mut(home).toggle_job(&id);
                            cx.notify()
                        }))
                        .child(
                            row()
                                .size(px(26.))
                                .rounded(gpui::px(2.))
                                .bg(tint)
                                .justify_center()
                                .flex_none()
                                .child(build_icon(path, 12., color)),
                        )
                        .child(
                            stack()
                                .gap_1()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .child(title),
                                )
                                .child(
                                    row()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .px_2()
                                                .rounded(gpui::px(2.))
                                                .bg(tint)
                                                .text_color(rgb(color))
                                                .child(caption),
                                        )
                                        .child(muted(p, date(job.submitted_at_ms, l))),
                                ),
                        )
                        .child(
                            muted(p, stages::elapsed(elapsed(job, now), l))
                                .font_family("Consolas")
                                .flex_none(),
                        ),
                )
                .when(can_reveal, |v| {
                    let outputs = output_paths(job);
                    if outputs.is_empty() {
                        return v;
                    }
                    let root = pr.rel_path.clone();
                    v.child(
                        row()
                            .id(("reveal-build", i))
                            .debug_selector(move || format!("studio-artifact-{i}"))
                            .cursor_pointer().map(crate::ui::pressable)
                            .size(px(30.))
                            .justify_center()
                            .rounded(px(4.))
                            .flex_none()
                            .text_color(rgb(p.muted))
                            .hover(move |v| v.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(
                                    l.t("打开构建产物所在位置", "Show build output in folder"),
                                ).rounded(crate::ui::control_radius())
                                .build(w, cx)
                            })
                            .child(Icon::default().path("lucide/FolderOpen.svg").size(px(16.)))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.reveal_artifact(root.clone(), outputs.clone(), cx)
                            })),
                    )
                });
            list = list.child(
                stack()
                    .flex_none()
                    .overflow_hidden()
                    .rounded(crate::ui::control_radius())
                    .border_1()
                    .border_color(rgb(if selected { p.ring } else { p.line }))
                    .child(head)
                    .when(selected, |v| v.child(self.job_details(job, i, home, p, cx))),
            );
        }
        list
    }
    fn job_details(
        &self,
        job: &BuildJob,
        i: usize,
        home: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let ui = self.shell.project.build_ui(home);
        let l = p.language;
        let mut out = stack()
            .debug_selector(move || format!("studio-job-detail-{i}"))
            .flex_none()
            .gap_1()
            .p_3()
            .bg(rgb(p.surface))
            .border_t_1()
            .border_color(rgb(p.line))
            .when(job.status==BuildJobStatus::Failed || job.error.is_some(), |d| d.child(repo::failure(job,p)))
            .child(
                row()
                    .justify_between()
                    .child(muted(p, l.t("详情", "Detail")).font_weight(FontWeight::SEMIBOLD))
                    .when_some(job.duration_ms, |v, n| {
                        v.child(muted(p, stages::elapsed(n, l)))
                    }),
            );
        for (index, event) in stages::steps(&job.events).into_iter().enumerate() {
            let expanded = ui.stage.as_ref() == Some(&event.stage);
            let name = event.stage.clone();
            let (icon, color) = step_icon(job.status, &event.kind, p);
            out = out.child(
                row()
                    .id(("stage-event", index))
                    .debug_selector(move || format!("studio-step-{index}"))
                    .flex_none()
                    .py_1()
                    .px_2()
                    .rounded(px(4.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .gap_2()
                    .hover(move |v| v.bg(rgb(p.hover)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.shell.project.build_ui_mut(home).toggle_stage(&name);
                        cx.notify()
                    }))
                    .child(build_icon(icon, 12., color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(stages::label(&event.stage, l)),
                    )
                    .child(
                        muted(
                            p,
                            event
                                .duration_ms
                                .map(|ms| stages::elapsed(ms, l))
                                .unwrap_or_else(|| "—".to_string()),
                        )
                        .font_family("Consolas"),
                    ),
            );
            if expanded && !event.detail.is_null() && event.detail.as_str() != Some("") {
                out = out.child(self.diagnostic(home, true, ui.step_log, p, cx));
                if ui.step_log {
                    out = out.child(
                        stack()
                            .flex_none()
                            .p_2()
                            .bg(rgb(p.bg))
                            .font_family("Consolas")
                            .text_size(px(12.))
                            .child(log_text(&event.detail)),
                    );
                }
            }
        }
        if job.status == BuildJobStatus::Failed || job.error.is_some() {
            // Keep the recorded phase and payload behind the explicit log disclosure.
            out=out.child(self.diagnostic(home,false,ui.raw_error,p,cx));
            if ui.raw_error {
                let failed=job.events.iter().rev().find(|e|matches!(e.kind,StageEventKind::Failed));
                let raw=job.error.as_deref().or_else(||failed.and_then(|e|e.detail.as_str())).unwrap_or_default();
                let phase=failed.map_or("project-preflight",|e|e.stage.as_str());
                out=out.child(div().font_family("Consolas").child(format!("[{phase}] {raw}")));
            }
        } else if let Some(result) = &job.result {
            out = out.child(
                muted(p, summary(result, l))
                    .mt_2()
                    .debug_selector(|| "studio-job-result".into()),
            );
            if result["scope"]
                .as_str()
                .is_some_and(|v| v.starts_with("map_resources"))
                && let Some(path) = result["path"].as_str()
            {
                out = out.child(
                    row()
                        .child(muted(p, l.t("输出文件", "Output file")).flex_none())
                        .child(path_text(p, "build-output", path)
                            .font_family("Consolas").text_color(rgb(p.muted))),
                );
            }
            if needs_runtime(result) {
                out = out.child(self.runtime_notice(home, job.id.clone(), p, cx));
            }
        }
        out
    }
    fn diagnostic(
        &self,
        home: bool,
        step: bool,
        open: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let l = p.language;
        let name = if step {
            "studio-stage-log"
        } else {
            "studio-job-error"
        };
        row().child(
            row()
                .id(name)
                .debug_selector(move || name.into())
                .cursor_pointer().map(crate::ui::pressable)
                .gap_1()
                .child(muted(p, if open { "▾" } else { "▸" }))
                .child(muted(p, l.t("原始信息", "Raw details")))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let ui = s.shell.project.build_ui_mut(home);
                    if step {
                        ui.step_log = !ui.step_log
                    } else {
                        ui.raw_error = !ui.raw_error
                    }
                    cx.notify()
                })),
        )
    }
    fn runtime_notice(&self, home: bool, job: String, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let ui = self.shell.project.build_ui(home);
        panel(p)
            .flex_none().gap_1().my_3().text_size(px(12.)).line_height(px(20.))
            .child(heading(l.t("需要共享 Uni Panel 运行库", "Shared Uni Panel runtime required")).text_size(px(12.)))
            .child(muted(p, l.t("每套游戏安装只加载一份 Uni Panel，供所有自定义建筑面板共用。", "Each game installation loads one Uni Panel runtime for all custom building panels.")))
            .child(muted(p, l.t("先选择游戏的 SimCityData 作为读取来源，再选择SimCityData 所在的游戏文件夹之外的文件夹保存导出包。导出后，关闭游戏并按共享运行库归档流程安装到 SimCityData。", "First select the game’s SimCityData as the source, then choose a folder outside the game installation to save the export. After exporting, close the game and install the runtime into SimCityData through the shared-runtime archive workflow.")))
            .child(row().mt_1().child(
                muted(p, l.t("导出共享 Uni Panel", "Export shared Uni Panel"))
                    .id("job-panel-runtime")
                    .underline()
                    .debug_selector(|| "job-panel-runtime".into())
                    .when(!self.shell.working, |link| link.cursor_pointer().map(crate::ui::pressable)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.export_shared_panel(home, job.clone(), cx)
                        }))),
            ))
            .when_some(ui.exported.as_deref(), |v, path| {
                v.child(row().my_1().child(
                    path_text(p, "panel-runtime-path", path).font_family("Consolas")
                        .text_size(px(11.)).text_color(rgb(p.muted))
                        .debug_selector(|| "panel-runtime-path".into()),
                ))
            })
            .when_some(ui.export_error.as_deref(), |v, code| {
                v.child(muted(p, export_failure(l, code))
                    .debug_selector(|| "panel-runtime-failure".into()))
            })
    }
    fn export_shared_panel(&mut self, home: bool, id: String, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        self.shell.project.build_ui_mut(home).export_error = None;
        let folder = |title: &'static str| PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(title.into()),
        };
        let l = self.language;
        let source = crate::ui::path_dialog::pick(
            cx,
            folder(l.t(
                "第 1 步：选择游戏的 SimCityData（读取来源）",
                "Step 1: Select the game’s SimCityData (source)",
            )),
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = source.await else {
                return;
            };
            let Some(src) = paths.pop() else { return };
            let Ok(output) = this.update(cx, |_, cx| {
                crate::ui::path_dialog::pick(
                    cx,
                    folder(l.t(
                        "第 2 步：选择导出保存位置（SimCityData 所在的游戏文件夹之外）",
                        "Step 2: Select an export destination outside the game installation",
                    )),
                )
            }) else {
                return;
            };
            let Ok(Ok(Some(mut paths))) = output.await else {
                return;
            };
            let Some(dst) = paths.pop() else { return };
            let _ = this.update(cx, |s, cx| {
                if s.shell.project.build_ui(home).selected.as_ref() != Some(&id) {
                    return;
                }
                s.service(
                    cx,
                    move |a| {
                        Ok(a.block_on(
                            service::asset_build_m1::panel::commands::panel_export_shared_runtime(
                                src.display().to_string(),
                                dst.display().to_string(),
                            ),
                        ))
                    },
                    move |s, result, _| {
                        let ui = s.shell.project.build_ui_mut(home);
                        if ui.selected.as_ref() == Some(&id) {
                            match result {
                                Ok(path) => ui.exported = Some(path),
                                Err(error) => ui.export_error = Some(error.message),
                            }
                        }
                    },
                )
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::needs_runtime;
    #[test]
    fn studio_build_steps_spin_only_while_running() {
        use super::{
            BuildJobStatus as Job, LOADER, Locale, Palette, StageEventKind as Step, step_icon,
        };
        let p = Palette::new(Locale(false), true);
        for job in [Job::Queued, Job::Running, Job::Finished, Job::Failed] {
            assert_eq!(
                step_icon(job, &Step::Started, p).0 == LOADER,
                job == Job::Running
            );
            assert_eq!(step_icon(job, &Step::Finished, p).0, "lucide/Check.svg");
            assert_eq!(step_icon(job, &Step::Failed, p).0, "lucide/X.svg");
        }
    }

    #[test]
    fn studio_panel_runtime_requirement_preserves_legacy_paths() {
        use serde_json::json;
        assert!(needs_runtime(&json!({"requiresPanelRuntime": true})));
        assert!(needs_runtime(&json!({"panelRuntime": "shared.package"})));
        assert!(!needs_runtime(&json!({"panelRuntime":"  "})));
        assert!(!needs_runtime(&json!({"requiresPanelRuntime":false})));
    }
}
