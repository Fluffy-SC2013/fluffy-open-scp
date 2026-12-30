use super::*;
use service::asset_build_m1::events::StageEventKind;
#[path = "project_tasks.rs"]
mod tasks;
use tasks::{TASKS, task_text};
#[path = "project_capture.rs"]
pub(super) mod capture;
#[path = "project_checks.rs"]
mod checks;
#[path = "projects.rs"]
mod projects;
#[path = "project_detail.rs"]
pub(super) mod repo;
#[path = "project_stages.rs"]
mod stages;
#[derive(Default)]
pub(super) struct Project {
    pub(super) map_scene: map_cities::scene::Workspace,
    pub(super) canvas: bool,
    section: repo::Tab,
    pub(super) source: Option<service::mod_project_repo::ModProjectRepoSummary>,
    pub(super) readme: Option<String>,
    pub(super) outline_loaded: bool,
    evidence: checks::Evidence,
    targets: capture::Targets,
    pub(super) folded: std::collections::HashSet<String>,
    pub selected: Option<ModProjectView>,
    pub entries: Vec<CodeTreeNode>,
    pub map: bool,
    pub kind_name: String,
    origin: Option<String>,
    pub camera: bool,
    task: Option<&'static str>,
    catalog: projects::Catalog,
    group: Option<i64>,
    creating: bool,
    editing: Option<ModProjectView>,
    pub(super) jobs: Vec<BuildJob>,
    detail: Option<String>,
    stage: Option<String>,
    generation: u64,
}
fn flatten(nodes: Vec<CodeTreeNode>, out: &mut Vec<CodeTreeNode>) {
    for mut n in nodes {
        let children = std::mem::take(&mut n.children);
        out.push(n);
        flatten(children, out)
    }
}
impl Studio {
    pub(super) fn choose_project(&mut self, p: ModProjectView, cx: &mut Context<Self>) {
        self.choose_project_page(p, Page::Files, cx)
    }
    fn choose_project_page(&mut self, p: ModProjectView, page: Page, cx: &mut Context<Self>) {
        if self.shell.project.selected.as_ref().map(|v| v.id) != Some(p.id) {
            if self.flow_guard(cx) {
                return;
            }
            if self.shell.project.canvas && self.changed() {
                self.navigate(Page::Editor, cx);
                self.toast(
                    toast::Notice::Warning(
                        "请先保存或放弃当前编辑。",
                        "Save or discard the current edits first.",
                    ),
                    cx,
                );
                return;
            }
            // A previous editor tab belongs to the old project, even when
            // the next project selects a different kind of editor.
            if let Some(i) = self
                .shell
                .tabs
                .iter()
                .position(|tab| self.is_project_detail(*tab))
            {
                self.shell.tabs[i] = page;
            }
            self.project_terrain = false;
            self.shell.flow.clear(cx);
            let generation = self.shell.project.generation + 1;
            self.shell.project = Project {
                selected: Some(p),
                catalog: std::mem::take(&mut self.shell.project.catalog),
                generation,
                ..Default::default()
            };
            self.shell.buffer = None;
        }
        self.shell.project.creating = false;
        self.shell.project.section = repo::Tab::Overview;
        self.navigate(page, cx);
        self.fetch_files_for(page, cx)
    }
    pub(super) fn create_project(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        if self.flow_guard(cx) {
            return;
        }
        let request = ModProjectCreateRequest {
            name: val(&self.shell.target, cx),
            group_id: self.shell.project.group,
            description: Some(val(&self.shell.description, cx).trim().to_owned())
                .filter(|v| !v.is_empty()),
            author: Some(val(&self.shell.author, cx).trim().to_owned()),
            mod_type: Some(kind.to_string()),
        };
        self.service(
            cx,
            move |a| a.block_on(mod_project_create(&a.state, request)),
            |s, p, cx| s.choose_project(p, cx),
        )
    }
    pub(super) fn fetch_files(&mut self, cx: &mut Context<Self>) {
        self.fetch_files_for(Page::Files, cx)
    }
    fn fetch_files_for(&mut self, page: Page, cx: &mut Context<Self>) {
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .map(|v| v.rel_path.clone())
        else {
            return;
        };
        let selected = self.shell.project.selected.as_ref().unwrap();
        let root = selected.folder_path.clone();
        if !selected.folder_exists {
            self.shell.project.entries.clear();
            self.shell.project.evidence = Default::default();
            return;
        }
        let details = page == Page::Files && self.shell.project.section != repo::Tab::Code;
        let code = page == Page::Files && self.shell.project.section == repo::Tab::Code;
        let capture = self.shell.project.section == repo::Tab::Capture;
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let tree = code_tree(
                        a.handle(),
                        &a.state,
                        CodeProjectRequest {
                            project: project.clone(),
                        },
                    )
                    .await?;
                    let read = code_read_text(
                        &a.state,
                        CodePathRequest {
                            project: project.clone(),
                            relative_path: "package.json".into(),
                        },
                    )
                    .await
                    .map_err(error_text)
                    .and_then(|v| {
                        serde_json::from_str(&v.content).map_err(|e| format!("package.json · {e}"))
                    });
                    let mut entries = vec![];
                    flatten(tree.entries, &mut entries);
                    let manifest = read.as_ref().ok().cloned().unwrap_or_default();
                    let kind = checks::kind(&manifest);
                    let evidence = if details {
                        let mut e =
                            checks::read(a, &project, &manifest, &entries, tree.truncated).await;
                        if let Err(err) = read {
                            e.errors.push(err);
                        }
                        Some(e)
                    } else {
                        None
                    };
                    let jobs = if details {
                        root.map(|root| a.queue().list(&root))
                    } else {
                        None
                    };
                    let targets = if capture && kind == "assets" {
                        Some(
                            capture::targets(a, &project, jobs.as_deref().unwrap_or_default())
                                .await,
                        )
                    } else {
                        None
                    };
                    let events = if capture {
                        Some(service::activity::activity_list_events(&a.state, Some(1000)).await)
                    } else {
                        None
                    };
                    let source = if code {
                        let summary = service::mod_project_repo::mod_project_repo_summary(
                            &a.state,
                            CodeProjectRequest {
                                project: project.clone(),
                            },
                        )
                        .await;
                        let readme = if let Some(entry) = entries
                            .iter()
                            .find(|e| e.relative_path.eq_ignore_ascii_case("README.md"))
                        {
                            Some(
                                code_read_text(
                                    &a.state,
                                    CodePathRequest {
                                        project,
                                        relative_path: entry.relative_path.clone(),
                                    },
                                )
                                .await,
                            )
                        } else {
                            None
                        };
                        Some((summary, readme))
                    } else {
                        None
                    };
                    Ok((
                        entries,
                        tree.truncated,
                        (kind, manifest["origin"].as_str().map(str::to_owned)),
                        evidence,
                        jobs,
                        (events, targets),
                        source,
                    ))
                })
            },
            move |s, (entries, truncated, (kind, origin), evidence, jobs, events, source), cx| {
                let pr = &mut s.shell.project;
                pr.map = kind == "map";
                pr.camera = kind == "camera";
                pr.kind_name = kind;
                pr.origin = origin;
                if let Some((summary, readme)) = source {
                    if !pr.outline_loaded {
                        pr.folded = entries
                            .iter()
                            .filter(|e| e.kind == "folder")
                            .map(|e| e.relative_path.clone())
                            .collect();
                        pr.outline_loaded = true;
                    }
                    pr.source = match summary {
                        Ok(value) => Some(value),
                        Err(err) => {
                            s.failed = Some(error_text(err));
                            None
                        }
                    };
                    pr.readme = match readme {
                        Some(Ok(value)) => Some(value.content),
                        Some(Err(err)) => {
                            s.failed = Some(error_text(err));
                            None
                        }
                        None => None,
                    };
                }
                pr.entries = entries;
                if let Some(e) = evidence {
                    pr.evidence = e;
                }
                if let Some(jobs) = jobs {
                    pr.jobs = jobs;
                }
                let (events, targets) = events;
                if let Some(targets) = targets {
                    pr.targets = targets
                }
                match events {
                    Some(Ok(events)) => s.shell.analysis.set_saved_events(&events, cx),
                    Some(Err(err)) => s.failed = Some(error_text(err)),
                    _ => {}
                }
                if s.shell.page == page && page == Page::Actions {
                    s.fetch_jobs(cx)
                }
                if truncated {
                    s.failed = Some(
                        s.language
                            .t("已达到文件树显示上限", "Project file tree limit reached")
                            .into(),
                    )
                }
            },
        )
    }
    pub(super) fn open_lot(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self
            .shell
            .project
            .selected
            .as_ref()
            .and_then(|v| v.folder_path.as_deref())
            .map(PathBuf::from)
        else {
            return;
        };
        self.open_lot_at(root, w, cx)
    }
    pub(super) fn open_lot_at(&mut self, root: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        self.confirm_view(w, cx, move |s, cx| {
            let services = s.shell.services.clone();
            let sheets = s.lot_sheets.clone();
            s.request(
                false,
                move || {
                    let mut doc = document::Document::painted_lot(&root, [32., 32.])?;
                    if let Some(a) = services {
                        let path = a
                            .block_on(settings_get(&a.state))
                            .ok()
                            .and_then(|s| s.game_data_path)
                            .unwrap_or_default();
                        crate::scene_floor::seed(&mut doc, &a, &path)?;
                        doc.lot_atlas = service::editor_packages::lot_surface(&a.state, &path)
                            .and_then(|b| sheets.decode(b));
                    }
                    Ok(Loaded::Doc(doc))
                },
                cx,
            )
        })
    }
    pub(super) fn open_project_view(&mut self, path: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self
            .shell
            .project
            .selected
            .as_ref()
            .and_then(|v| v.folder_path.as_ref())
        else {
            return;
        };
        let path = PathBuf::from(root).join(path);
        if path.extension().is_some_and(|e| e == "package") {
            return self.browse(path.display().to_string(), cx);
        }
        self.confirm_view(w, cx, move |s, cx| s.load(path, Open::Auto, cx))
    }
    pub(super) fn confirm_view(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        next: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if self.busy || self.shell.working {
            return;
        }
        if !self.changed() {
            return next(self, cx);
        }
        let l = self.language;
        let q = w.prompt(
            PromptLevel::Warning,
            l.t(
                "放弃视图中未保存的修改？",
                "Discard unsaved viewport changes?",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = q.await {
                let _ = this.update(cx, next);
            }
        })
        .detach()
    }
    pub(super) fn save_project_details(&mut self, cx: &mut Context<Self>) {
        if self.flow_guard(cx) {
            return;
        }
        let Some(edit) = &self.shell.project.editing else {
            return;
        };
        let request = ModProjectUpdateRequest {
            id: edit.id,
            name: val(&self.shell.target, cx),
            description: Some(val(&self.shell.description, cx).trim().to_owned())
                .filter(|v| !v.is_empty()),
            group_id: self.shell.project.group,
            status: edit.status.clone(),
        };
        self.service(
            cx,
            move |a| a.block_on(mod_project_update(&a.state, request)),
            |s, v, cx| {
                if s.shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|p| p.id == v.id)
                {
                    if s.shell
                        .project
                        .selected
                        .as_ref()
                        .is_some_and(|old| old.rel_path != v.rel_path)
                    {
                        s.shell.flow.clear(cx);
                        s.shell.buffer = None;
                        s.shell.project.entries.clear();
                        s.shell.project.jobs.clear();
                        s.shell.project.folded.clear();
                    }
                    s.shell.project.selected = Some(v)
                }
                s.shell.project.editing = None;
                s.refresh(cx)
            },
        )
    }
    pub(super) fn fetch_jobs(&mut self, cx: &mut Context<Self>) {
        let Some(root) = self
            .shell
            .project
            .selected
            .as_ref()
            .and_then(|p| p.folder_path.clone())
        else {
            return;
        };
        self.service(
            cx,
            move |a| a.block_on(build_queue_list(a.queue(), root)),
            |s, jobs, cx| s.jobs(jobs, cx),
        )
    }
    fn jobs(&mut self, jobs: Vec<BuildJob>, cx: &mut Context<Self>) {
        let pending = jobs
            .iter()
            .any(|j| matches!(j.status, BuildJobStatus::Queued | BuildJobStatus::Running));
        self.shell.project.jobs = jobs;
        self.shell.project.generation += 1;
        let generation = self.shell.project.generation;
        if pending {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.shell.page == Page::Actions && s.shell.project.generation == generation {
                        s.fetch_jobs(cx)
                    }
                });
            })
            .detach();
        }
    }
    pub(super) fn build_project(&mut self, cx: &mut Context<Self>) {
        if self.flow_guard(cx) {
            return;
        }
        let Some(project) = self.shell.project.selected.clone() else {
            return;
        };
        self.build_saved_project(project, false, cx)
    }
    fn build_saved_project(&mut self, project: ModProjectView, home: bool, cx: &mut Context<Self>) {
        if home && self.flow_guard(cx) {
            return;
        }
        let pid = project.id;
        let Some(root) = project.folder_path else {
            return;
        };
        if self.changed() || self.shell.text_changed(cx) || self.shell.camera.changed(cx) {
            self.failed = Some(
                self.language
                    .t(
                        "请先保存文件和视图，再构建已保存的项目。",
                        "Save file and viewport edits before building the saved project.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        self.service(
            cx,
            move |a| {
                let r = a.enqueue(root.clone(), Some(project.name));
                Ok((a.queue().list(&root), r))
            },
            move |s, (jobs, result), cx| {
                if let Ok(response) = &result {
                    let id = response
                        .get("jobId")
                        .or_else(|| response.get("id"))
                        .and_then(|v| v.as_str());
                    if let Some(job) = jobs
                        .iter()
                        .find(|job| Some(job.id.as_str()) == id)
                        .or_else(|| jobs.first())
                    {
                        s.track_build(job, cx);
                    }
                }
                let e = result.err();
                if !home {
                    s.shell.project.detail = None;
                    s.shell.project.stage = None;
                    s.jobs(jobs.clone(), cx);
                }
                s.focus_catalog_build(pid, jobs, cx);
                if e.is_none() {
                    s.toast(toast::Notice::Info("已加入构建队列", "Build queued"), cx);
                }
                s.failed = e.map(error_text)
            },
        )
    }
    pub(super) fn actions_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(pr) = &self.shell.project.selected else {
            return stack();
        };
        self.build_actions_panel(pr, false, p, cx)
    }

    // Both BuildActionsCard and the project Actions tab use BuildActionsPanel.vue.
    fn build_actions_panel(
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
            .cursor_pointer()
            .hover(move |d| d.bg(rgb(p.brand)))
            .on_click(cx.listener(move |s, _, _, cx| {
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
                    .child(Icon::default().path("lucide/Hammer.svg").size(px(16.))),
            )
            .child(
                stack()
                    .child(heading(l.t("构建项目", "Build project")))
                    .child(div().text_size(px(12.)).child(caption)),
            );
        stack()
            .gap_3()
            .pt_1()
            .when(!home, |d| d.flex_1())
            .when(home, |d| d.flex_none())
            .child(
                row()
                    .p_3()
                    .rounded(px(4.))
                    .flex_none()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(if p.dark { 0x192641 } else { p.surface }))
                    .child(
                        stack()
                            .flex_1()
                            .gap_1()
                            .child(
                                muted(p, l.t("生产构建", "Production build"))
                                    .text_color(rgb(p.primary))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(muted(p, hint)),
                    )
                    .child(build),
            )
            .child(
                row()
                    .flex_none()
                    .child(
                        muted(p, l.t("构建任务", "Build jobs"))
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        muted(p, count.to_string())
                            .rounded_full()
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
                                .rounded_full()
                                .border_1()
                                .border_color(rgb(p.line))
                                .text_color(rgb(p.muted))
                                .child(Icon::default().path("lucide/ListTodo.svg").size(px(17.))),
                        )
                        .child(muted(p, l.t("暂无构建任务", "No build jobs yet"))),
                )
            })
            .when(count > 0, |d| {
                d.child(
                    stack()
                        .when(home, |d| d.flex_none().h(px(296.)))
                        .when(!home, |d| d.flex_1())
                        .child(self.job_history(pr, home, p, cx)),
                )
            })
    }
    fn job_history(&self, pr: &ModProjectView, home: bool, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let project = &self.shell.project;
        let (jobs, detail) = if home {
            (&project.catalog.jobs, &project.catalog.detail)
        } else {
            (&project.jobs, &project.detail)
        };
        let mut list = scroll("job-list");
        for (i, j) in jobs.iter().enumerate() {
            let id = j.id.clone();
            let status = match j.status {
                BuildJobStatus::Queued => l.t("等待中", "Queued"),
                BuildJobStatus::Running => l.t("构建中", "Running"),
                BuildJobStatus::Finished => l.t("已完成", "Finished"),
                BuildJobStatus::Failed => l.t("失败", "Failed"),
            };
            let selected = detail.as_ref().map_or(i == 0, |sel| *sel == j.id);
            list = list.child(
                item(("job", i), selected, cx, move |s, _, cx| {
                    let pr = &mut s.shell.project;
                    if home {
                        pr.catalog.detail = Some(id.clone());
                        pr.catalog.stage = None
                    } else {
                        pr.detail = Some(id.clone());
                        pr.stage = None
                    }
                    cx.notify()
                })
                .h(px(48.))
                .child(
                    stack()
                        .child(status)
                        .child(muted(p, j.id.clone()).truncate()),
                ),
            );
        }
        let mut events = scroll("job-events");
        if let Some(job) = jobs
            .iter()
            .find(|v| Some(&v.id) == detail.as_ref())
            .or_else(|| jobs.first())
        {
            events = events.child(heading(
                job.label.clone().unwrap_or_else(|| job.schema.clone()),
            ));
            let ms = job.duration_ms.unwrap_or_else(|| {
                let start = job.started_at_ms.unwrap_or(job.submitted_at_ms);
                job.finished_at_ms
                    .unwrap_or_else(|| chrono::Utc::now().timestamp_millis().max(0) as u64)
                    .saturating_sub(start)
            });
            let mut bar = row().child(muted(p, stages::elapsed(ms, l)));
            if job.status == BuildJobStatus::Finished {
                let project = pr.rel_path.clone();
                let mut outputs = Vec::new();
                if let Some(result) = &job.result {
                    for value in [&result["distribution"]["path"], &result["path"]] {
                        if let Some(path) = value.as_str().and_then(stages::artifact) {
                            outputs.push(path)
                        }
                    }
                }
                bar=bar.child(ctl("reveal-build",l.t("打开构建产物所在位置","Show build output"),false,cx,move |s,_,cx|{
                    let (project,outputs)=(project.clone(),outputs.clone());
                    s.service(cx,move |a|{
                        for path in outputs {
                            let request=CodeExplorerRequest{project:project.clone(),relative_path:Some(path)};
                            if a.block_on(code_open_in_explorer(&a.state,request)).is_ok(){return Ok(true)}
                        }
                        Ok(false)
                    },|s,found,_|{
                        if !found {s.failed=Some(s.language.t("无法打开这次构建的产物。请检查项目目录，若产物已被清理，请重新构建。","The build output is unavailable. Check the project folder or rebuild if the files were removed.").to_owned())}
                    })
                }));
            }
            events = events.child(bar).child(repo::failure(job, p));
            let expanded = if home {
                &project.catalog.stage
            } else {
                &project.stage
            };
            for (idx, event) in stages::steps(&job.events).into_iter().enumerate() {
                let duration = event
                    .duration_ms
                    .map(|ms| stages::elapsed(ms, l))
                    .unwrap_or_default();
                let key = event.stage.clone();
                let active = expanded.as_ref() == Some(&key);
                let status = match event.kind {
                    StageEventKind::Started => l.t("进行中", "Running"),
                    StageEventKind::Finished => l.t("完成", "Finished"),
                    StageEventKind::Failed => l.t("失败", "Failed"),
                };
                events = events.child(
                    item(("stage-event", idx), active, cx, move |s, _, cx| {
                        let pr = &mut s.shell.project;
                        let sel = if home {
                            &mut pr.catalog.stage
                        } else {
                            &mut pr.stage
                        };
                        *sel = (!active).then(|| key.clone());
                        cx.notify()
                    })
                    .debug_selector(move || format!("studio-step-{idx}").into())
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(stages::label(&event.stage, l)),
                    )
                    .child(muted(p, format!("{status}   {duration}"))),
                );
                if active && !event.detail.is_null() {
                    let value = event
                        .detail
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{:#}", event.detail));
                    events = events.child(
                        stack()
                            .flex_none()
                            .gap_1()
                            .p_2()
                            .child(muted(p, event.stage.clone()))
                            .child(div().font_family("Consolas").child(value)),
                    )
                }
            }
            if let Some(result) = &job.result {
                events = events.child(muted(p, result.to_string()))
            }
        } else {
            events = events.child(muted(p, l.t("尚无构建记录", "No builds yet")))
        }
        div()
            .flex()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(panel(p).w(px(245.)).child(list))
            .child(panel(p).flex_1().child(events))
    }
}

#[cfg(all(test, feature = "overview-tests"))]
#[path = "project_headless.rs"]
mod headless;
