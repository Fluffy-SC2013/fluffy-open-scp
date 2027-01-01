use super::*;
use service::asset_build_m1::events::StageEventKind;
#[path = "project_tasks.rs"]
mod tasks;
use tasks::{TASKS, task_text};
#[path = "project_actions.rs"]
mod actions;
#[path = "project_capture.rs"]
pub(super) mod capture;
#[path = "project_checks.rs"]
mod checks;
#[path = "project_metadata.rs"]
mod metadata;
#[path = "projects.rs"]
mod projects;
#[path = "project_detail.rs"]
pub(super) mod repo;
#[path = "project_scene_issues.rs"]
pub(super) mod scene;
#[path = "project_stages.rs"]
pub(super) mod stages;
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
    actions: actions::Panel,
    scene_issues: Vec<scene::Issue>,
    pub(super) scene_focus: Option<scene::Issue>,
    metadata: Option<metadata::Metadata>,
    reload_metadata: bool,
    sheet: Option<metadata::SourceSheet>,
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
            self.leave_map_workspace();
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
        self.read_service(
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
                // Prepare DX12 while the overview is visible. The task is
                // shared by subsequent opens and never delays this page.
                if kind == "map" && details {
                    s.prepare_graphics(false, cx);
                }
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
        let selected = self.shell.project.selected.as_ref().unwrap();
        let project = selected.rel_path.clone();
        let id = selected.id;
        let check = self.shell.project.kind_name == "assets";
        self.read_service(
            cx,
            move |a| {
                a.block_on(async {
                    let issues = if check {
                        scene::saved(a, &project, &root).await
                    } else {
                        vec![]
                    };
                    let jobs = build_queue_list(a.queue(), root).await?;
                    Ok((issues, jobs))
                })
            },
            move |s, (issues, jobs), cx| {
                if s.shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|selected| selected.id == id)
                {
                    s.shell.project.scene_issues = issues;
                    s.jobs(jobs, cx);
                }
            },
        )
    }
    fn jobs(&mut self, jobs: Vec<BuildJob>, cx: &mut Context<Self>) {
        let pending = jobs
            .iter()
            .any(|j| matches!(j.status, BuildJobStatus::Queued | BuildJobStatus::Running));
        self.shell.project.actions.retain(&jobs);
        self.shell.project.jobs = jobs;
        self.shell.project.generation += 1;
        let generation = self.shell.project.generation;
        if pending {
            // A background poll updates only this project. Reloading the whole
            // page on every queue tick would interrupt expanding a run or stage.
            let Some(app) = self.shell.services.clone() else {
                return;
            };
            let Some(root) = self
                .shell
                .project
                .selected
                .as_ref()
                .and_then(|pr| pr.folder_path.clone())
            else {
                return;
            };
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                if this.upgrade().is_none() {
                    return;
                }
                let jobs = cx
                    .background_executor()
                    .spawn(async move { app.queue().list(&root) })
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.shell.page == Page::Actions && s.shell.project.generation == generation {
                        s.jobs(jobs, cx);
                        cx.notify();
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
            self.build_failure(Some(
                self.language
                    .t(
                        "请先保存文件和视图，再构建已保存的项目。",
                        "Save file and viewport edits before building the saved project.",
                    )
                    .into(),
            ));
            cx.notify();
            return;
        }
        self.service(
            cx,
            move |a| {
                let r = a.enqueue(root.clone(), None);
                Ok((a.queue().list(&root), r))
            },
            move |s, (jobs, result), cx| {
                let panel = actions::Panel::submitted(&jobs, &result);
                if let Some(job) = jobs
                    .iter()
                    .find(|job| Some(&job.id) == panel.selected.as_ref())
                {
                    s.track_build(job, cx);
                }
                let e = result.err();
                if !home {
                    s.shell.project.actions = panel.clone();
                    s.jobs(jobs.clone(), cx);
                }
                s.focus_catalog_build(pid, jobs, cx);
                s.shell.project.catalog.actions = panel;
                if e.is_none() {
                    s.push_toast(toast::Notice::Info("已加入构建队列", "Build queued"), true, cx);
                }
                s.build_failure(e.map(error_text))
            },
        )
    }
}

#[cfg(all(test, feature = "overview-tests"))]
#[path = "project_headless.rs"]
mod headless;
