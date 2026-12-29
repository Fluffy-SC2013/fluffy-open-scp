use super::*;
use service::asset_build_m1::events::StageEventKind;
#[derive(Default)]
pub(super) struct Project {
    pub selected: Option<ModProjectView>,
    pub entries: Vec<CodeTreeNode>,
    pub map: bool,
    pub kind_name: String,
    pub camera: bool,
    pub(super) kind: usize,
    group: Option<i64>,
    creating: bool,
    editing: Option<ModProjectView>,
    pub(super) jobs: Vec<BuildJob>,
    detail: Option<String>,
    generation: u64,
}
const KINDS: [(&str, &str, &str); 10] = [
    ("assets", "建筑与资产", "Building & assets"),
    ("map", "地图", "Map"),
    ("road", "道路", "Road"),
    ("map_resources", "地图资源", "Map resources"),
    ("picture_filter", "画面滤镜", "Picture filter"),
    ("camera", "相机", "Camera"),
    ("numeric_tuning", "数值调整", "Numeric tuning"),
    ("vanilla_variant", "原版变体", "Vanilla variant"),
    ("gameplay", "玩法", "Gameplay"),
    ("code", "代码", "Code"),
];
fn flatten(nodes: Vec<CodeTreeNode>, out: &mut Vec<CodeTreeNode>) {
    for mut n in nodes {
        let children = std::mem::take(&mut n.children);
        out.push(n);
        flatten(children, out)
    }
}
impl Studio {
    pub(super) fn choose_project(&mut self, p: ModProjectView, cx: &mut Context<Self>) {
        if self.shell.project.selected.as_ref().map(|v| v.id) != Some(p.id) {
            if self.flow_guard(cx) {
                return;
            }
            self.shell.flow.clear(cx);
            let generation = self.shell.project.generation + 1;
            self.shell.project = Project {
                selected: Some(p),
                generation,
                ..Default::default()
            };
            if self.shell.page != Page::Files {
                self.shell.buffer = None
            }
        }
        self.shell.project.creating = false;
        self.navigate(Page::Files, cx);
        self.fetch_files(cx)
    }
    pub(super) fn create_project(&mut self, cx: &mut Context<Self>) {
        if self.flow_guard(cx) {
            return;
        }
        let request = ModProjectCreateRequest {
            name: val(&self.shell.target, cx),
            group_id: self.shell.project.group,
            description: Some(val(&self.shell.description, cx)),
            author: Some(val(&self.shell.author, cx)),
            mod_type: Some(KINDS[self.shell.project.kind].0.to_string()),
        };
        self.service(
            cx,
            move |a| a.block_on(mod_project_create(&a.state, request)),
            |s, p, cx| s.choose_project(p, cx),
        )
    }
    pub(super) fn fetch_files(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .map(|v| v.rel_path.clone())
        else {
            return;
        };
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
                    let manifest = code_read_text(
                        &a.state,
                        CodePathRequest {
                            project,
                            relative_path: "package.json".into(),
                        },
                    )
                    .await
                    .ok()
                    .and_then(|d| serde_json::from_str::<serde_json::Value>(&d.content).ok())
                    .unwrap_or_default();
                    let map = manifest["mod_type"] == "map";
                    let camera = manifest["mod_type"] == "camera";
                    let mut entries = vec![];
                    flatten(tree.entries, &mut entries);
                    Ok((
                        entries,
                        map,
                        camera,
                        tree.truncated,
                        manifest["mod_type"].as_str().unwrap_or_default().to_owned(),
                    ))
                })
            },
            |s, (entries, map, camera, truncated, kind), _| {
                s.shell.project.kind_name = kind;
                s.shell.project.entries = entries;
                s.shell.project.map = map;
                s.shell.project.camera = camera;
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
            description: Some(val(&self.shell.description, cx)),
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
                    s.shell.project.selected = Some(v)
                }
                s.shell.project.editing = None;
                s.refresh(cx)
            },
        )
    }
    fn group_controls(&self, cx: &Context<Self>) -> Div {
        let l = self.language;
        let mut controls = stack()
            .gap_2()
            .child(Input::new(&self.shell.group_input))
            .child(ctl(
                "add-group",
                l.t("新建分组", "Create group"),
                false,
                cx,
                |s, _, cx| {
                    let name = val(&s.shell.group_input, cx);
                    s.service(
                        cx,
                        move |a| {
                            a.block_on(mod_group_create(&a.state, ModGroupNameRequest { name }))
                        },
                        |s, g, cx| {
                            s.shell.project.group = Some(g.id);
                            s.read_desk(cx)
                        },
                    )
                },
            ));
        if let Some(id) = self.shell.project.group {
            controls = controls.child(
                row()
                    .child(ctl(
                        "rename-group",
                        l.t("重命名", "Rename"),
                        false,
                        cx,
                        move |s, _, cx| {
                            let name = val(&s.shell.group_input, cx);
                            s.service(
                                cx,
                                move |a| {
                                    a.block_on(mod_group_rename(
                                        &a.state,
                                        ModGroupRenameRequest { id, name },
                                    ))
                                },
                                |s, _, cx| s.read_desk(cx),
                            )
                        },
                    ))
                    .child(ctl(
                        "delete-group",
                        l.t("删除", "Delete"),
                        false,
                        cx,
                        move |_, w, cx| {
                            let q = w.prompt(
                                PromptLevel::Warning,
                                l.t("删除当前分组？", "Delete the selected group?"),
                                None,
                                &[l.t("取消", "Cancel"), l.t("删除", "Delete")],
                                cx,
                            );
                            cx.spawn(async move |this, cx| {
                                if let Ok(1) = q.await {
                                    let _ = this.update(cx, |s, cx| {
                                        s.service(
                                            cx,
                                            move |a| {
                                                a.block_on(mod_group_delete(
                                                    &a.state,
                                                    ModGroupIdRequest { id },
                                                ))
                                            },
                                            |s, _, cx| {
                                                s.shell.project.group = None;
                                                s.read_desk(cx)
                                            },
                                        )
                                    });
                                }
                            })
                            .detach();
                        },
                    )),
            );
        }
        controls
    }
    pub(super) fn projects_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.desk;
        let selection = self.shell.project.group;
        let mut groups = scroll("groups").child(
            item("all", selection.is_none(), cx, |s, _, cx| {
                s.shell.project.group = None;
                cx.notify()
            })
            .child(l.t("全部项目", "All projects")),
        );
        for (i, g) in d.groups.iter().enumerate() {
            let id = g.id;
            groups = groups.child(
                item(("group", i), selection == Some(id), cx, move |s, _, cx| {
                    s.shell.project.group = Some(id);
                    cx.notify()
                })
                .child(g.name.clone()),
            )
        }
        let side = panel(p)
            .w(px(198.))
            .p_3()
            .child(heading(l.t("项目分组", "Project groups")))
            .child(groups)
            .child(self.group_controls(cx));
        let mut body = panel(p).flex_1();
        if let Some(pr) = &self.shell.project.editing {
            let mut status = row().child(muted(p, l.t("状态", "Status")));
            for (id, label) in [
                ("active", l.t("开发中", "Active")),
                ("released", l.t("已发布", "Released")),
                ("archived", l.t("已归档", "Archived")),
            ] {
                status = status.child(ctl(id, label, pr.status == id, cx, move |s, _, cx| {
                    if let Some(pr) = &mut s.shell.project.editing {
                        pr.status = id.into()
                    }
                    cx.notify()
                }))
            }
            body = body
                .child(heading(l.t("项目资料", "Project details")))
                .child(muted(p, l.t("名称", "Name")))
                .child(Input::new(&self.shell.target))
                .child(muted(p, l.t("描述", "Description")))
                .child(Input::new(&self.shell.description))
                .child(status)
                .child(muted(
                    p,
                    l.t(
                        "左侧选择所属分组，选择全部项目可取消分组。",
                        "Choose a group at left or All projects to ungroup.",
                    ),
                ))
                .child(
                    row()
                        .child(ctl(
                            "save-details",
                            l.t("保存", "Save"),
                            true,
                            cx,
                            |s, _, cx| s.save_project_details(cx),
                        ))
                        .child(ctl(
                            "cancel-details",
                            l.t("取消", "Cancel"),
                            false,
                            cx,
                            |s, _, cx| {
                                s.shell.project.editing = None;
                                cx.notify()
                            },
                        )),
                )
        } else if self.shell.project.creating {
            let mut form = scroll("new-project")
                .gap_3()
                .child(heading(l.t("新建项目", "Create project")));
            for (label, f) in [
                (l.t("名称", "Name"), &self.shell.target),
                (l.t("作者", "Author"), &self.shell.author),
                (l.t("描述", "Description"), &self.shell.description),
            ] {
                form = form.child(
                    row()
                        .child(muted(p, label).w(px(78.)))
                        .child(div().flex_1().child(Input::new(f))),
                )
            }
            let mut kinds = row().flex_wrap().gap_2();
            for (i, (_, zh, en)) in KINDS.iter().enumerate() {
                kinds = kinds.child(ctl(
                    ("kind", i),
                    l.t(zh, en),
                    i == self.shell.project.kind,
                    cx,
                    move |s, _, cx| {
                        s.shell.project.kind = i;
                        cx.notify()
                    },
                ))
            }
            body = body.child(
                form.child(muted(p, l.t("项目类型", "Project type")))
                    .child(kinds)
                    .child(
                        row()
                            .child(ctl(
                                "create",
                                l.t("创建并打开", "Create and open"),
                                true,
                                cx,
                                |s, w, cx| s.guard(w, cx, |s, _, cx| s.create_project(cx)),
                            ))
                            .child(ctl(
                                "cancel",
                                l.t("取消", "Cancel"),
                                false,
                                cx,
                                |s, _, cx| {
                                    s.shell.project.creating = false;
                                    cx.notify()
                                },
                            )),
                    ),
            )
        } else {
            let mut projects = scroll("projects");
            let mut total = 0;
            for (i, v) in d
                .projects
                .iter()
                .enumerate()
                .filter(|(_, v)| selection.is_none() || selection == v.group_id)
            {
                total += 1;
                let pr = v.clone();
                let edit = v.clone();
                projects = projects.child(
                    item(
                        ("project", i),
                        self.shell
                            .project
                            .selected
                            .as_ref()
                            .is_some_and(|a| a.id == v.id),
                        cx,
                        move |s, w, cx| {
                            let p = pr.clone();
                            s.guard(w, cx, move |s, _, cx| s.choose_project(p, cx))
                        },
                    )
                    .h(px(52.))
                    .child(
                        stack()
                            .flex_1()
                            .child(heading(v.name.clone()).truncate())
                            .child(
                                muted(
                                    p,
                                    v.description
                                        .clone()
                                        .filter(|x| !x.is_empty())
                                        .unwrap_or_else(|| v.rel_path.clone()),
                                )
                                .truncate(),
                            ),
                    )
                    .child(muted(
                        p,
                        if v.folder_exists {
                            match v.status.as_str() {
                                "active" => l.t("开发中", "Active"),
                                "released" => l.t("已发布", "Released"),
                                "archived" => l.t("已归档", "Archived"),
                                other => other,
                            }
                            .to_owned()
                        } else {
                            l.t("目录缺失", "Missing folder").into()
                        },
                    ))
                    .child(ctl(
                        ("details", i),
                        l.t("资料", "Details"),
                        false,
                        cx,
                        move |s, w, cx| {
                            cx.stop_propagation();
                            if s.shell.working {
                                return;
                            }
                            s.shell.project.group = edit.group_id;
                            s.shell.project.editing = Some(edit.clone());
                            s.shell.target = field(w, cx, edit.name.clone());
                            s.shell.description =
                                field(w, cx, edit.description.clone().unwrap_or_default());
                            cx.notify()
                        },
                    ))
                    .child("›"),
                )
            }
            body = body
                .child(
                    row()
                        .justify_between()
                        .child(heading(format!("{}  ·  {total}", l.t("项目", "Projects"))))
                        .child(ctl(
                            "create-project",
                            l.t("新建项目", "New project"),
                            true,
                            cx,
                            |s, w, cx| {
                                s.shell.target = field(w, cx, "");
                                s.shell.description = field(w, cx, "");
                                s.shell.project.creating = true;
                                cx.notify()
                            },
                        )),
                )
                .child(projects);
        }
        div()
            .flex()
            .gap_2()
            .min_h_0()
            .flex_1()
            .child(side)
            .child(body)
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
                Ok((a.queue().list(&root), r.err()))
            },
            |s, (jobs, e), cx| {
                s.shell.project.detail = None;
                s.jobs(jobs, cx);
                s.failed = e.map(error_text)
            },
        )
    }
    pub(super) fn actions_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let project = &self.shell.project;
        let Some(pr) = &project.selected else {
            return stack();
        };
        let mut list = scroll("job-list");
        for (i, j) in project.jobs.iter().enumerate() {
            let id = j.id.clone();
            let status = match j.status {
                BuildJobStatus::Queued => l.t("等待中", "Queued"),
                BuildJobStatus::Running => l.t("构建中", "Running"),
                BuildJobStatus::Finished => l.t("已完成", "Finished"),
                BuildJobStatus::Failed => l.t("失败", "Failed"),
            };
            let selected = project.detail.as_ref().map_or(i == 0, |sel| *sel == j.id);
            list = list.child(
                item(("job", i), selected, cx, move |s, _, cx| {
                    s.shell.project.detail = Some(id.clone());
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
        if let Some(job) = project
            .jobs
            .iter()
            .find(|v| Some(&v.id) == project.detail.as_ref())
            .or_else(|| project.jobs.first())
        {
            events = events.child(heading(
                job.label.clone().unwrap_or_else(|| job.schema.clone()),
            ));
            if let Some(error) = &job.error {
                events = events.child(div().text_color(rgb(p.danger)).child(error.clone()))
            }
            for event in &job.events {
                let duration = event
                    .duration_ms
                    .map(|v| format!("{v} ms"))
                    .unwrap_or_default();
                events = events.child(
                    stack()
                        .gap_1()
                        .py_2()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .child(heading(format!(
                            "{}  ·  {}   {duration}",
                            event.stage,
                            match event.kind {
                                StageEventKind::Started => l.t("开始", "Started"),
                                StageEventKind::Finished => l.t("完成", "Finished"),
                                StageEventKind::Failed => l.t("失败", "Failed"),
                            }
                        )))
                        .child(muted(p, event.detail.to_string())),
                )
            }
            if let Some(result) = &job.result {
                events = events.child(muted(p, result.to_string()))
            }
        } else {
            events = events.child(muted(p, l.t("尚无构建记录", "No builds yet")))
        }
        stack()
            .flex_1()
            .gap_3()
            .child(
                row()
                    .child(heading(pr.name.clone()).flex_1())
                    .child(ctl(
                        "back-files",
                        l.t("项目文件", "Files"),
                        false,
                        cx,
                        |s, w, cx| s.go(Page::Files, w, cx),
                    ))
                    .child(ctl(
                        "build",
                        l.t("构建已保存的项目", "Build saved project"),
                        true,
                        cx,
                        |s, _, cx| s.build_project(cx),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_1()
                    .min_h_0()
                    .child(panel(p).w(px(245.)).child(list))
                    .child(panel(p).flex_1().child(events)),
            )
    }
}
