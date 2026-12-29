use super::*;
use service::{ResourceAnnotation, ResourceAnnotationInput, activity::*};
#[derive(Default)]
pub(super) struct Desk {
    preview: bool,
    pub projects: Vec<ModProjectView>,
    pub groups: Vec<service::ModProjectGroup>,
    docs: Vec<WorkspaceEntry>,
    notes: Vec<ResourceAnnotation>,
    events: Vec<service::ActivityEvent>,
    recent: Vec<service::Package>,
    game: Option<String>,
    workspace: Option<String>,
    candidates: Vec<GameDirectoryStatus>,
    pub pending: Option<Draft>,
    sync: Option<(LegacySyncStatus, LegacySyncStatus)>,
}
#[derive(Clone)]
pub(super) enum File {
    Markdown,
    Code(String),
    Note(ResourceAnnotation),
}
impl File {
    fn page(&self) -> Page {
        match self {
            Self::Markdown => Page::Docs,
            Self::Code(_) => Page::Files,
            Self::Note(_) => Page::Notes,
        }
    }
}
pub(super) struct Draft {
    file: File,
    path: String,
    text: String,
    revision: String,
}
impl Draft {
    fn note(n: ResourceAnnotation) -> Self {
        Self {
            path: n.title.clone(),
            text: n.content.clone(),
            revision: String::new(),
            file: File::Note(n),
        }
    }
    fn code(project: String, d: CodeTextDocument) -> Self {
        Self {
            path: d.relative_path,
            text: d.content,
            revision: d.revision,
            file: File::Code(project),
        }
    }
    fn doc(d: MarkdownDocument) -> Self {
        Self {
            path: d.relative_path,
            text: d.content,
            revision: d.revision,
            file: File::Markdown,
        }
    }
}
pub(super) struct Buffer {
    original: Draft,
    pub(super) input: Entity<InputState>,
    title: Entity<InputState>,
    topic: Entity<InputState>,
}
impl Buffer {
    pub fn changed(&self, cx: &App) -> bool {
        let orig = &self.original;
        val(&self.input, cx) != orig.text
            || matches!(&orig.file,File::Note(n) if n.id==0 || n.title!=val(&self.title,cx) || n.topic!=val(&self.topic,cx))
    }
}
impl Studio {
    pub(super) fn mount_buffer(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.shell.desk.pending.take() {
            self.shell.desk.preview = false;
            let input = cx.new(|cx| {
                let state = InputState::new(w, cx);
                let state = match d.file {
                    File::Code(_) => state
                        .code_editor(if d.path.ends_with(".json") {
                            "json"
                        } else {
                            "text"
                        })
                        .line_number(true)
                        .soft_wrap(false),
                    _ => state.multi_line(true),
                };
                state.default_value(d.text.clone())
            });
            let title = field(w, cx, d.path.clone());
            let topic = field(
                w,
                cx,
                match &d.file {
                    File::Note(n) => n.topic.clone(),
                    _ => String::new(),
                },
            );
            self.shell.buffer = Some(Buffer {
                original: d,
                input,
                title,
                topic,
            });
        }
    }
    pub(super) fn read_desk(&mut self, cx: &mut Context<Self>) {
        let page = self.shell.page;
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let s = &a.state;
                    let mut desk = Desk::default();
                    let mut errors = vec![];
                    macro_rules! fetch {
                        ($field:ident,$op:expr) => {
                            match $op.await {
                                Ok(v) => desk.$field = v,
                                Err(e) => errors.push(error_text(e)),
                            }
                        };
                    }
                    if matches!(page, Page::Overview | Page::Projects) {
                        fetch!(projects, mod_project_list(s));
                        fetch!(groups, mod_group_list(s));
                    }
                    if matches!(page, Page::Overview | Page::Docs) {
                        fetch!(docs, workspace_list(s));
                    }
                    if matches!(page, Page::Overview | Page::Notes) {
                        fetch!(notes, annotations_list(s, None));
                    }
                    if matches!(page, Page::Overview | Page::Activity) {
                        fetch!(
                            events,
                            activity_list_events(
                                s,
                                Some(if page == Page::Overview { 10 } else { 500 })
                            )
                        );
                        fetch!(recent, activity_list_packages(s, Some(50)));
                    }
                    if page == Page::Settings {
                        desk.game = settings_get(s).await?.game_data_path;
                        desk.workspace = workspace_get(s).await?.root_path;
                        desk.sync = Some((
                            workspace_legacy_status(s).await?,
                            studio_legacy_status(s).await?,
                        ));
                    }
                    Ok((desk, errors))
                })
            },
            move |s, (desk, errors), _| {
                let d = &mut s.shell.desk;
                if matches!(page, Page::Overview | Page::Projects) {
                    d.projects = desk.projects;
                    d.groups = desk.groups
                }
                if matches!(page, Page::Overview | Page::Docs) {
                    d.docs = desk.docs
                }
                if matches!(page, Page::Overview | Page::Notes) {
                    d.notes = desk.notes
                }
                if matches!(page, Page::Overview | Page::Activity) {
                    d.events = desk.events;
                    d.recent = desk.recent
                }
                if page == Page::Settings {
                    d.game = desk.game;
                    d.workspace = desk.workspace;
                    d.sync = desk.sync
                }
                if !errors.is_empty() {
                    s.failed = Some(errors.join("\n"))
                }
            },
        )
    }
    fn pick_folder(&self, game: bool, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.language.t("选择目录", "Select folder").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = dialog.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    s.set_folder(game, path.display().to_string(), cx)
                });
            }
        })
        .detach()
    }
    fn set_folder(&mut self, game: bool, path: String, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    if game {
                        settings_set_game_directory(&a.state, GameDirectoryRequest { path })
                            .await?;
                    } else {
                        workspace_set_root(&a.state, WorkspaceRootRequest { path }).await?;
                    }
                    Ok(())
                })
            },
            move |s, _, cx| {
                if !game
                    && matches!(
                        s.shell.buffer.as_ref().map(|b| &b.original.file),
                        Some(File::Markdown)
                    )
                {
                    s.shell.buffer = None
                }
                s.read_desk(cx)
            },
        )
    }
    pub(super) fn settings_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.desk;
        let mut page = scroll("settings").gap_3().child(
            panel(p)
                .child(heading(l.t("外观", "Appearance")))
                .child(
                    row()
                        .child(muted(p, l.t("主题", "Theme")).w(px(108.)))
                        .child(ctl(
                            "light",
                            l.t("浅色", "Light"),
                            !p.dark,
                            cx,
                            |s, w, cx| s.theme(false, w, cx),
                        ))
                        .child(ctl(
                            "dark",
                            l.t("深色", "Dark"),
                            p.dark,
                            cx,
                            |s, w, cx| s.theme(true, w, cx),
                        )),
                )
                .child(
                    row()
                        .child(muted(p, l.t("界面语言", "Language")).w(px(108.)))
                        .child(ctl("zh", "简体中文", !l.0, cx, |s, _, cx| {
                            if s.language.0 {
                                s.change_language(cx)
                            }
                        }))
                        .child(ctl("en", "English", l.0, cx, |s, _, cx| {
                            if !s.language.0 {
                                s.change_language(cx)
                            }
                        })),
                ),
        );
        for (game, name, path) in [
            (true, l.t("游戏数据目录", "Game data folder"), &d.game),
            (false, l.t("文档工作区", "Document workspace"), &d.workspace),
        ] {
            let mut section = panel(p)
                .child(heading(name))
                .child(muted(
                    p,
                    path.clone()
                        .unwrap_or_else(|| l.t("尚未配置", "Not configured").to_owned()),
                ))
                .child(
                    row()
                        .child(ctl(
                            ("choose", game as usize),
                            l.t("选择目录", "Choose folder"),
                            false,
                            cx,
                            move |s, w, cx| s.guard(w, cx, move |s, _, cx| s.pick_folder(game, cx)),
                        ))
                        .when(game, |r| {
                            r.child(ctl(
                                "detect",
                                l.t("自动检测", "Detect"),
                                false,
                                cx,
                                |s, _, cx| {
                                    s.service(
                                        cx,
                                        |a| a.block_on(game_directory_detect(&a.state)),
                                        |s, v, _| s.shell.desk.candidates = v.candidates,
                                    )
                                },
                            ))
                        }),
                );
            if game {
                for (i, c) in d.candidates.iter().enumerate() {
                    let path = c.path.clone();
                    section = section.child(
                        item(("candidate", i), false, cx, move |s, _, cx| {
                            s.set_folder(true, path.clone(), cx)
                        })
                        .child(c.path.clone()),
                    )
                }
            }
            page = page.child(section)
        }
        if let Some((docs, mods)) = &d.sync {
            for (i, info) in [docs, mods].into_iter().enumerate() {
                if info.can_sync {
                    page = page.child(
                        panel(p)
                            .child(heading(format!(
                                "{} · {}",
                                l.t("历史目录", "Previous folder"),
                                info.pending_count
                            )))
                            .child(muted(p, info.legacy_dir.clone().unwrap_or_default()))
                            .child(ctl(
                                ("sync", i),
                                l.t("合并到内部目录", "Merge into managed folder"),
                                false,
                                cx,
                                move |s, w, cx| {
                                    s.guard(w, cx, move |s, _, cx| {
                                        s.service(
                                            cx,
                                            move |a| {
                                                a.block_on(async {
                                                    if i == 0 {
                                                        workspace_sync_legacy(&a.state).await
                                                    } else {
                                                        studio_sync_legacy(&a.state).await
                                                    }
                                                })
                                            },
                                            |s, _, cx| {
                                                s.shell.buffer = None;
                                                s.read_desk(cx)
                                            },
                                        )
                                    })
                                },
                            )),
                    )
                }
            }
        }
        stack().flex_1().child(page)
    }
    pub(super) fn overview(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.desk;
        let mut metrics = row().gap_3();
        for (page, n) in [
            (Page::Projects, d.projects.len()),
            (
                Page::Docs,
                d.docs.iter().filter(|i| i.kind != "folder").count(),
            ),
            (Page::Notes, d.notes.len()),
            (Page::Packages, d.recent.len()),
        ] {
            metrics = metrics.child(
                panel(p)
                    .id(("metric", page as usize))
                    .flex_1()
                    .gap_2()
                    .cursor_pointer()
                    .hover(move |v| v.border_color(rgb(p.brand)))
                    .child(muted(
                        p,
                        if page == Page::Packages {
                            l.t("最近的资源包", "Recent packages")
                        } else {
                            page.title(l)
                        },
                    ))
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(n.to_string()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.go(page, w, cx))),
            )
        }
        let mut left = panel(p)
            .flex_1()
            .child(heading(l.t("最近的资源包", "Recent packages")));
        let mut recent = scroll("recent");
        for (i, v) in d.recent.iter().enumerate() {
            let path = v.path.clone();
            let label = PathBuf::from(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            recent = recent.child(
                item(("recent", i), false, cx, move |s, _, cx| {
                    s.browse(path.clone(), cx)
                })
                .child(div().flex_1().truncate().child(label))
                .child(muted(p, v.entry_count.to_string())),
            )
        }
        if d.recent.is_empty() {
            recent = recent.child(muted(p, l.t("暂无打开记录", "No recent packages")))
        }
        left = left.child(recent).child(
            row()
                .child(ctl(
                    "browse",
                    l.t("打开资源包", "Open package"),
                    true,
                    cx,
                    |s, _, cx| s.pick_package(cx),
                ))
                .child(ctl(
                    "studio",
                    l.t("进入工作室", "Mod studio"),
                    false,
                    cx,
                    |s, w, cx| s.go(Page::Projects, w, cx),
                )),
        );
        stack().flex_1().gap_3().child(metrics).child(
            div()
                .flex()
                .gap_2()
                .flex_1()
                .min_h_0()
                .gap_3()
                .child(left)
                .child(self.activity_view(p, cx)),
        )
    }
    pub(super) fn activity_view(&self, p: Palette, _: &Context<Self>) -> Div {
        let l = self.language;
        let mut rows = scroll("events");
        for event in &self.shell.desk.events {
            rows = rows.child(
                stack()
                    .flex_none()
                    .gap_1()
                    .py_2()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(muted(p, format!("{}   ·   {}", event.topic, event.level)))
                    .child(event.message.clone()),
            )
        }
        if self.shell.desk.events.is_empty() {
            rows = rows.child(muted(p, l.t("暂无活动记录", "No activity yet")))
        }
        panel(p)
            .flex_1()
            .child(heading(l.t("近期活动", "Recent activity")))
            .child(rows)
    }
    pub(super) fn guard(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        proceed: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.shell.working {
            return;
        }
        if !self.shell.text_changed(cx) {
            return proceed(self, w, cx);
        }
        let l = self.language;
        let prompt = w.prompt(
            PromptLevel::Warning,
            l.t("放弃未保存的文本修改？", "Discard unsaved text edits?"),
            None,
            &[l.t("继续编辑", "Keep editing"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = prompt.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    s.shell.buffer = None;
                    proceed(s, w, cx)
                });
            }
        })
        .detach()
    }
    fn open_text(&mut self, path: String, project: Option<String>, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    if let Some(project) = project {
                        let doc = code_read_text(
                            &a.state,
                            CodePathRequest {
                                project: project.clone(),
                                relative_path: path,
                            },
                        )
                        .await?;
                        Ok(Draft::code(project, doc))
                    } else {
                        workspace_read_markdown(
                            &a.state,
                            RelativePathRequest {
                                relative_path: path,
                            },
                        )
                        .await
                        .map(Draft::doc)
                    }
                })
            },
            |s, d, _| s.shell.desk.pending = Some(d),
        )
    }
    pub(super) fn open_note(&mut self, n: ResourceAnnotation, cx: &mut Context<Self>) {
        self.shell.desk.pending = Some(Draft::note(n));
        self.navigate(Page::Notes, cx);
        self.read_desk(cx)
    }
    pub(super) fn create_entry(&mut self, folder: bool, cx: &mut Context<Self>) {
        let mut relative_path = val(&self.shell.name, cx);
        let project = self
            .shell
            .project
            .selected
            .as_ref()
            .filter(|_| self.shell.page == Page::Files)
            .map(|p| p.rel_path.clone());
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let s = &a.state;
                    if let Some(project) = project {
                        let doc = code_write_text(
                            s,
                            CodeWriteTextRequest {
                                project: project.clone(),
                                relative_path,
                                content: String::new(),
                                expected_revision: None,
                            },
                        )
                        .await?;
                        Ok(Some(Draft::code(project, doc)))
                    } else if folder {
                        workspace_create_folder(s, RelativePathRequest { relative_path }).await?;
                        Ok(None)
                    } else {
                        if !relative_path.to_ascii_lowercase().ends_with(".md") {
                            relative_path.push_str(".md")
                        }
                        workspace_create_markdown(
                            s,
                            CreateMarkdownRequest {
                                relative_path,
                                content: String::new(),
                            },
                        )
                        .await
                        .map(|d| Some(Draft::doc(d)))
                    }
                })
            },
            |s, d, cx| {
                s.shell.desk.pending = d;
                s.refresh(cx)
            },
        )
    }
    pub(super) fn save_text(&mut self, cx: &mut Context<Self>) {
        let Some(b) = &self.shell.buffer else { return };
        let file = b.original.file.clone();
        let relative_path = b.original.path.clone();
        let content = val(&b.input, cx);
        let expected_revision = Some(b.original.revision.clone());
        let title = val(&b.title, cx);
        let topic = val(&b.topic, cx);
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let s = &a.state;
                    match file {
                        File::Code(project) => code_write_text(
                            s,
                            CodeWriteTextRequest {
                                project: project.clone(),
                                relative_path,
                                content,
                                expected_revision,
                            },
                        )
                        .await
                        .map(|d| Draft::code(project, d)),
                        File::Markdown => workspace_write_markdown(
                            s,
                            WriteMarkdownRequest {
                                relative_path,
                                content,
                                expected_revision,
                            },
                        )
                        .await
                        .map(Draft::doc),
                        File::Note(n) => {
                            if n.id == 0 {
                                annotation_create(
                                    s,
                                    ResourceAnnotationInput {
                                        title,
                                        content,
                                        topic,
                                        package_path: n.package_path,
                                        type_id: n.type_id,
                                        group_id: n.group_id,
                                        instance: n.instance,
                                    },
                                )
                                .await
                                .map(Draft::note)
                            } else {
                                annotation_update(
                                    s,
                                    AnnotationUpdateRequest {
                                        id: n.id,
                                        title,
                                        topic,
                                        content,
                                    },
                                )
                                .await
                                .map(Draft::note)
                            }
                        }
                    }
                })
            },
            |s, d, cx| {
                if let Some(b) = &mut s.shell.buffer {
                    b.original = d
                }
                if s.shell.page == Page::Notes {
                    s.read_desk(cx)
                }
                s.saved = true;
            },
        )
    }
    pub(super) fn organize_doc(&mut self, rename: bool, cx: &mut Context<Self>) {
        let Some(b) = &self.shell.buffer else { return };
        let relative_path = b.original.path.clone();
        if !matches!(b.original.file, File::Markdown) {
            return;
        }
        if b.changed(cx) {
            self.failed = Some(
                self.language
                    .t("请先保存文档", "Save the document first")
                    .into(),
            );
            cx.notify();
            return;
        }
        let dest = val(&self.shell.name, cx);
        if rename && !dest.to_ascii_lowercase().ends_with(".md") {
            self.failed = Some(
                self.language
                    .t("新名称需要以 .md 结尾", "The new name must end in .md")
                    .into(),
            );
            cx.notify();
            return;
        }
        let path = PathBuf::from(&relative_path);
        let next = if rename {
            path.with_file_name(&dest)
        } else {
            PathBuf::from(&dest).join(path.file_name().unwrap_or_default())
        };
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    if rename {
                        workspace_rename(
                            &a.state,
                            RenameRequest {
                                relative_path,
                                new_name: dest,
                            },
                        )
                        .await
                    } else {
                        workspace_move(
                            &a.state,
                            MoveRequest {
                                relative_path,
                                target_directory: dest,
                            },
                        )
                        .await
                    }
                })
            },
            move |s, entries, _| {
                s.shell.desk.docs = entries;
                if let Some(b) = &mut s.shell.buffer {
                    b.original.path = next.display().to_string().replace('\\', "/");
                }
                s.saved = true;
            },
        )
    }
    fn remove_note(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t("删除这条笔记？", "Delete this note?"),
            None,
            &[l.t("取消", "Cancel"), l.t("删除", "Delete")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| a.block_on(annotation_delete(&a.state, id)),
                        |s, _, cx| {
                            s.shell.buffer = None;
                            s.refresh(cx)
                        },
                    )
                });
            }
        })
        .detach()
    }
    pub(super) fn library_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = self.shell.page;
        let l = self.language;
        let mut side = panel(p).w(px(270.)).flex_none().p_3();
        let mut list = scroll("documents");
        if page == Page::Notes {
            side = side.child(heading(page.title(l)));
            for (i, n) in self.shell.desk.notes.iter().enumerate() {
                let note = n.clone();
                list = list.child(
                    item(
                        ("note", i),
                        self.shell.buffer.as_ref().is_some_and(
                            |b| matches!(&b.original.file,File::Note(active) if active.id==n.id),
                        ),
                        cx,
                        move |s, w, cx| {
                            let n = note.clone();
                            s.guard(w, cx, move |s, _, cx| s.open_note(n, cx))
                        },
                    )
                    .child(muted(p, n.topic.clone()))
                    .child(div().truncate().child(n.title.clone())),
                )
            }
        } else {
            side = side
                .child(muted(p, l.t("相对路径", "Relative path")))
                .child(Input::new(&self.shell.name))
                .child(
                    row()
                        .child(ctl(
                            "new-file",
                            l.t("新建文件", "New file"),
                            true,
                            cx,
                            |s, w, cx| s.guard(w, cx, |s, _, cx| s.create_entry(false, cx)),
                        ))
                        .when(page == Page::Docs, |r| {
                            r.child(ctl(
                                "folder",
                                l.t("新建目录", "New folder"),
                                false,
                                cx,
                                |s, _, cx| s.create_entry(true, cx),
                            ))
                        }),
                );
            if page == Page::Docs
                && self
                    .shell
                    .buffer
                    .as_ref()
                    .is_some_and(|b| matches!(&b.original.file, File::Markdown))
            {
                side = side
                    .child(muted(
                        p,
                        l.t(
                            "在上方输入新文件名或目标目录",
                            "Enter a new filename or target folder above",
                        ),
                    ))
                    .child(
                        row()
                            .child(ctl(
                                "rename",
                                l.t("重命名", "Rename"),
                                false,
                                cx,
                                |s, _, cx| s.organize_doc(true, cx),
                            ))
                            .child(ctl(
                                "move",
                                l.t("移动到目录", "Move to folder"),
                                false,
                                cx,
                                |s, _, cx| s.organize_doc(false, cx),
                            )),
                    );
            }
            let project = self
                .shell
                .project
                .selected
                .as_ref()
                .filter(|_| page == Page::Files);
            if let Some(pr) = project {
                if self.shell.project.camera {
                    side = side.child(ctl(
                        "open-camera",
                        l.t("编辑相机", "Edit camera"),
                        true,
                        cx,
                        |s, w, cx| s.open_camera_project(w, cx),
                    ))
                }
                side = side.child(heading(pr.name.clone())).child(
                    row()
                        .child(ctl("jobs", "Actions", false, cx, |s, w, cx| {
                            s.go(Page::Actions, w, cx)
                        }))
                        .when(self.shell.project.map, |r| {
                            r.child(ctl(
                                "viewport",
                                l.t("打开地图", "Open map"),
                                false,
                                cx,
                                |s, w, cx| s.open_project_view("package.json", w, cx),
                            ))
                        }),
                );
            }
            let entries: Vec<_> = if project.is_some() {
                self.shell
                    .project
                    .entries
                    .iter()
                    .map(|d| (&d.relative_path, d.kind))
                    .collect()
            } else {
                self.shell
                    .desk
                    .docs
                    .iter()
                    .map(|d| (&d.relative_path, d.kind))
                    .collect()
            };
            for (i, (path, kind)) in entries.into_iter().enumerate() {
                if kind == "folder" {
                    list = list.child(muted(p, format!("▾   {path}")).mt_2());
                    continue;
                }
                let file = path.clone();
                let root = project.map(|v| v.rel_path.clone());
                list = list.child(
                    item(
                        ("file", i),
                        self.shell.buffer.as_ref().is_some_and(|b| {
                            b.original.file.page() == page && b.original.path == *path
                        }),
                        cx,
                        move |s, w, cx| {
                            let path = file.clone();
                            let root = root.clone();
                            if root.is_some()
                                && (path.ends_with(".png")
                                    || path.ends_with(".rw4")
                                    || path.ends_with("asset.lot.json")
                                    || path.ends_with(".package"))
                            {
                                return s.open_project_view(&path, w, cx);
                            }
                            s.guard(w, cx, move |s, _, cx| s.open_text(path, root, cx))
                        },
                    )
                    .child(div().truncate().child(path.clone())),
                )
            }
        }
        let mut right = panel(p).flex_1();
        if let Some(b) = self
            .shell
            .buffer
            .as_ref()
            .filter(|b| b.original.file.page() == page)
        {
            let mut bar = row();
            if let File::Note(n) = &b.original.file {
                bar = bar
                    .child(muted(p, l.t("主题", "Topic")))
                    .child(
                        div()
                            .w(px(128.))
                            .child(Input::new(&b.topic).disabled(self.shell.working)),
                    )
                    .child(muted(p, l.t("标题", "Title")))
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&b.title).disabled(self.shell.working)),
                    );
                if n.id != 0 {
                    let id = n.id;
                    bar = bar.child(ctl(
                        "delete",
                        l.t("删除", "Delete"),
                        false,
                        cx,
                        move |s, w, cx| s.remove_note(id, w, cx),
                    ))
                }
                right = right.child(muted(
                    p,
                    format!(
                        "{:08X} · {:08X} · {:08X}    {}",
                        n.type_id, n.group_id, n.instance, n.package_path
                    ),
                ));
            } else {
                bar = bar.child(heading(b.original.path.clone()).flex_1().truncate())
            }
            let preview = self.shell.desk.preview && page != Page::Files;
            if page != Page::Files {
                bar = bar.child(ctl(
                    "preview",
                    if preview {
                        l.t("编辑", "Edit")
                    } else {
                        l.t("预览", "Preview")
                    },
                    false,
                    cx,
                    |s, _, cx| {
                        s.shell.desk.preview = !s.shell.desk.preview;
                        cx.notify()
                    },
                ))
            }
            let content = if preview {
                gpui_component::text::TextView::markdown(
                    "document-preview",
                    b.input.read(cx).value(),
                    w,
                    cx,
                )
                .selectable(true)
                .scrollable(true)
                .into_any_element()
            } else {
                Input::new(&b.input)
                    .disabled(self.shell.working)
                    .h_full()
                    .appearance(false)
                    .into_any_element()
            };
            right = right
                .child(bar.child(ctl(
                    "save-text",
                    l.t("保存", "Save"),
                    true,
                    cx,
                    |s, _, cx| s.save_text(cx),
                )))
                .child(div().flex_1().min_h_0().child(content))
                .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key == "s"
                        && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform)
                    {
                        s.save_text(cx)
                    }
                }));
        } else {
            right = right.justify_center().items_center().child(muted(
                p,
                if page == Page::Notes {
                    l.t(
                        "点击笔记，或在资源包中选择一个资源添加笔记",
                        "Select a note or annotate a resource in Packages",
                    )
                } else {
                    l.t("选择要编辑的文件", "Choose a file to edit")
                },
            ))
        }
        div()
            .flex()
            .gap_2()
            .min_h_0()
            .flex_1()
            .child(side.child(list))
            .child(right)
    }
}
