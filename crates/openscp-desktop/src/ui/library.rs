use super::*;
#[path = "documents.rs"]
mod documents;
#[path = "markdown.rs"]
mod markdown;
#[path = "notes.rs"]
mod notes;
#[path = "preview.rs"]
pub(super) mod preview;
#[path = "project_code.rs"]
mod project_code;
pub(super) use preview::syntax_theme;
#[path = "settings_page.rs"]
mod settings_page;
#[cfg(all(feature = "shell-smoke", debug_assertions))]
#[path = "workspace_smoke.rs"]
mod workspace_smoke;
use service::{ResourceAnnotation, ResourceAnnotationInput, activity::*};
#[derive(Default)]
pub(super) struct Desk {
    preview: bool,
    tabs: documents::Documents,
    annotations: notes::Notes,
    legacy: Option<LegacySyncStatus>,
    documents_syncing: bool,
    synced_documents: Option<u64>,
    pub projects: Vec<ModProjectView>,
    pub groups: Vec<service::ModProjectGroup>,
    docs: Vec<WorkspaceEntry>,
    notes: Vec<ResourceAnnotation>,
    pub(super) events: Vec<service::ActivityEvent>,
    recent: Vec<service::Package>,
    game: Option<String>,
    workspace: Option<String>,
    candidates: Vec<GameDirectoryStatus>,
    setup: settings_page::Setup,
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
#[derive(Clone)]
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
#[derive(Clone)]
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
        if self.shell.page == Page::Notes {
            self.shell.desk.annotations.setup(self.language, w, cx);
        }
        let mut drafts = std::mem::take(&mut self.shell.desk.tabs.restore);
        let restoring = !drafts.is_empty();
        let reveal = restoring || self.shell.desk.pending.is_some();
        if let Some(d) = self.shell.desk.pending.take() {
            drafts.push(d)
        }
        for d in drafts {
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
            let buffer = Buffer {
                original: d,
                input,
                title,
                topic,
            };
            if matches!(buffer.original.file, File::Markdown) {
                cx.subscribe(
                    &buffer.input,
                    |_, _, _: &gpui_component::input::InputEvent, cx| cx.notify(),
                )
                .detach();
                self.shell.desk.tabs.install(buffer.clone());
                if !restoring {
                    self.shell.desk.tabs.select_new();
                    self.shell.desk.tabs.persist()
                }
            }
            if !restoring {
                self.shell.buffer = Some(buffer)
            }
        }
        if restoring {
            self.shell.desk.tabs.select_restored()
        }
        if reveal {
            self.shell.desk.tabs.reveal(&self.shell.document_strip);
        }
    }
    pub(super) fn read_desk(&mut self, cx: &mut Context<Self>) {
        let page = self.shell.page;
        let restore = !self.shell.desk.tabs.loaded;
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
                    if matches!(page, Page::Projects) {
                        fetch!(projects, mod_project_list(s));
                        fetch!(groups, mod_group_list(s));
                    }
                    if matches!(page, Page::Docs) {
                        fetch!(docs, workspace_list(s));
                        desk.workspace = workspace_get(s).await?.root_path;
                        desk.legacy = Some(workspace_legacy_status(s).await?);
                        if restore {
                            desk.tabs
                                .read(a, desk.workspace.as_deref(), &desk.docs)
                                .await;
                        }
                    }
                    if matches!(page, Page::Notes) {
                        fetch!(notes, annotations_list(s, None));
                        match service::effect_annotations::effect_annotations_list(s, None).await {
                            Ok(effects) => desk.annotations.effects = effects,
                            Err(e) => errors.push(error_text(e)),
                        }
                    }
                    if matches!(page, Page::Activity | Page::Runtime) {
                        fetch!(events, activity_list_events(s, Some(500)));
                        fetch!(recent, activity_list_packages(s, Some(50)));
                    }
                    if page == Page::Settings {
                        desk.setup.loaded = true;
                        match settings_get(s).await {
                            Ok(status) => {
                                desk.setup.ready = settings_page::ready(&status);
                                desk.game = status.game_data_path;
                            }
                            Err(e) => desk.setup.error = Some(e),
                        }
                        match game_directory_detect(s).await {
                            Ok(scan) => {
                                desk.candidates = settings_page::candidates(scan.candidates)
                            }
                            Err(_) => desk.setup.scan_failed = true,
                        }
                        desk.workspace = workspace_get(s).await?.root_path;
                        desk.sync = Some((
                            workspace_legacy_status(s).await?,
                            studio_legacy_status(s).await?,
                        ));
                    }
                    Ok((desk, errors))
                })
            },
            move |s, (desk, errors), cx| {
                let d = &mut s.shell.desk;
                if matches!(page, Page::Projects) {
                    d.projects = desk.projects;
                    d.groups = desk.groups
                }
                if matches!(page, Page::Docs) {
                    d.docs = desk.docs;
                    d.workspace = desk.workspace.clone();
                    d.legacy = desk.legacy;
                    if restore && !d.tabs.loaded {
                        d.tabs = desk.tabs
                    }
                }
                if matches!(page, Page::Notes) {
                    d.notes = desk.notes;
                    d.annotations.effects = desk.annotations.effects;
                    d.annotations.reindex(&d.notes, cx);
                }
                if matches!(page, Page::Activity | Page::Runtime) {
                    s.shell.analysis.set_saved_events(&desk.events, cx);
                    d.events = desk.events;
                    d.recent = desk.recent
                }
                if page == Page::Settings {
                    d.game = desk.game;
                    d.candidates = desk.candidates;
                    d.setup = desk.setup;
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
        let dialog = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(self.language.t("选择目录", "Select folder").into()),
            },
        );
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
                if !game {
                    s.shell.desk.tabs = Default::default()
                }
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
        self.settings_page(p, cx)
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
        // Markdown tabs own their buffers independently of the project or
        // annotation editor and survive opening a different kind of file.
        if !self
            .shell
            .buffer
            .as_ref()
            .is_some_and(|b| !matches!(b.original.file, File::Markdown) && b.changed(cx))
        {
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
        self.create_entry_at(folder, val(&self.shell.name, cx), cx)
    }
    fn create_entry_at(&mut self, folder: bool, mut relative_path: String, cx: &mut Context<Self>) {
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
                if s.shell.page == Page::Docs {
                    s.shell.desk.tabs.finish_action()
                }
                s.shell.desk.pending = d;
                s.refresh(cx)
            },
        )
    }
    pub(super) fn save_text(&mut self, cx: &mut Context<Self>) {
        let source = if self.shell.page == Page::Docs {
            self.shell.desk.tabs.current()
        } else {
            self.shell.buffer.as_ref()
        };
        let Some(b) = source else { return };
        let file = b.original.file.clone();
        if matches!(file, File::Markdown) && b.original.revision.is_empty() {
            return;
        }
        let markdown_path = matches!(file, File::Markdown).then(|| b.original.path.clone());
        let relative_path = b.original.path.clone();
        let content = val(&b.input, cx);
        let expected_revision =
            (!b.original.revision.is_empty()).then(|| b.original.revision.clone());
        let title = val(&b.title, cx);
        let topic = val(&b.topic, cx);
        self.service(
            cx,
            move |a| {
                Ok(a.block_on(async {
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
                }))
            },
            move |s, result, cx| {
                let d = match result {
                    Ok(d) => d,
                    Err(e) => {
                        if let Some(path) = markdown_path {
                            s.shell.desk.tabs.failed(&path, error_text(e));
                        } else {
                            s.failed = Some(error_text(e))
                        }
                        return;
                    }
                };
                if matches!(d.file, File::Markdown) {
                    s.shell.desk.tabs.saved(d.clone());
                    if let Some(b) = &mut s.shell.buffer
                        && matches!(b.original.file, File::Markdown)
                        && b.original.path == d.path
                    {
                        b.original = d
                    }
                } else if let Some(b) = &mut s.shell.buffer {
                    b.original = d
                }
                if s.shell.page == Page::Notes {
                    s.read_desk(cx)
                }
                s.saved = true;
            },
        )
    }
    fn remove_note(&mut self, id: i64, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "删除这条批注？此操作不可恢复。",
                "Delete this note? This can't be undone.",
            ),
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
                        move |s, _, cx| {
                            if s.shell.buffer.as_ref().is_some_and(
                                |b| matches!(&b.original.file, File::Note(n) if n.id==id),
                            ) {
                                s.shell.buffer = None;
                            }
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
        if page == Page::Docs {
            return self.documents_view(p, w, cx);
        }
        if page == Page::Notes {
            return self.notes_view(p, w, cx);
        }
        let entries = &self.shell.project.entries;
        let files = entries.iter().filter(|entry| entry.kind == "file").count();
        let mut side = panel(p)
            .rounded(px(4.))
            .p_0()
            .gap_0()
            .overflow_hidden()
            .child(
                row()
                    .flex_none()
                    .gap_2()
                    .px_2()
                    .h(px(30.))
                    .bg(rgb(p.hover))
                    .child(
                        row()
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(p.line))
                            .px_2()
                            .bg(rgb(p.bg))
                            .child(Icon::default().path("lucide/GitBranch.svg").size(px(12.)))
                            .child("main"),
                    )
                    .child(
                        muted(
                            p,
                            format!(
                                "{} {} · {} {}",
                                files,
                                l.t("文件", "files"),
                                entries.len() - files,
                                l.t("文件夹", "folders")
                            ),
                        )
                        .flex_1(),
                    )
                    .child(
                        div()
                            .id("reload-tree")
                            .cursor_pointer()
                            .text_color(rgb(p.muted))
                            .child(Icon::default().path("lucide/RefreshCw.svg").size(px(13.)))
                            .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                    )
                    .child(ctl(
                        "reveal-folder",
                        l.t("在文件夹中打开", "Open in folder"),
                        true,
                        cx,
                        |s, _, cx| s.reveal_project_file(None, cx),
                    )),
            );
        let mut list = stack()
            .id("documents")
            .w_full()
            .overflow_y_scroll()
            .gap_0()
            .flex_none();
        {
            let project = self
                .shell
                .project
                .selected
                .as_ref()
                .filter(|_| page == Page::Files);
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
                let depth = path.matches(['/', '\\']).count();
                let folded = &self.shell.project.folded;
                if path
                    .match_indices(['/', '\\'])
                    .any(|(i, _)| folded.contains(&path[..i]))
                {
                    continue;
                }
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                if kind == "folder" {
                    let folder = path.clone();
                    let closed = folded.contains(path);
                    list = list.child(
                        item(("project-folder", i), false, cx, move |s, _, cx| {
                            let set = &mut s.shell.project.folded;
                            if !set.remove(&folder) {
                                set.insert(folder.clone());
                            }
                            cx.notify()
                        })
                        .pl(px(5. + depth as f32 * 12.))
                        .child(
                            Icon::new(if closed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronDown
                            })
                            .size(px(12.)),
                        )
                        .child(div().flex_1().truncate().child(name)),
                    );
                    continue;
                }
                let manifest = path == "package.json";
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
                    .when(manifest, |d| {
                        d.debug_selector(|| "project-manifest-entry".into())
                    })
                    .pl(px(12. + depth as f32 * 12.))
                    .child(
                        Icon::default()
                            .path("lucide/FileText.svg")
                            .size(px(13.))
                            .text_color(rgb(if p.dark { 0x82e68b } else { 0x005d43 })),
                    )
                    .child(div().flex_1().truncate().child(name))
                    .when_some(
                        self.shell
                            .project
                            .entries
                            .get(i)
                            .and_then(|node| node.size)
                            .map(|size| format!("{size} B")),
                        |d, size| d.child(muted(p, size)),
                    ),
                )
            }
        }
        let visible = entries
            .iter()
            .filter(|node| {
                !node
                    .relative_path
                    .match_indices(['/', '\\'])
                    .any(|(i, _)| self.shell.project.folded.contains(&node.relative_path[..i]))
            })
            .count();
        let height = (visible as f32 * 32.).clamp(32., 240.);
        side = side.child(
            list.h(px(height))
                .flex_basis(px(height))
                .debug_selector(|| "project-file-list".into()),
        );
        if self
            .shell
            .buffer
            .as_ref()
            .is_some_and(|b| matches!(b.original.file, File::Code(_)))
        {
            div()
                .flex()
                .gap_2()
                .min_h_0()
                .flex_1()
                .child(
                    side.w(px(285.))
                        .flex_none()
                        .child(Input::new(&self.shell.name))
                        .child(ctl(
                            "new-file",
                            l.t("新建文件", "New file"),
                            true,
                            cx,
                            |s, w, cx| s.guard(w, cx, |s, _, cx| s.create_entry(false, cx)),
                        )),
                )
                .child(self.text_panel(p, w, cx))
        } else {
            self.project_readme(side, p, w, cx)
        }
    }
    fn text_panel(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = self.shell.page;
        let l = p.language;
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
            let can_preview =
                page != Page::Files || b.original.path.to_ascii_lowercase().ends_with(".md");
            let preview = self.shell.desk.preview && can_preview;
            if page == Page::Files {
                bar = bar.child(ctl(
                    "close-code",
                    l.t("返回文件列表", "Back to files"),
                    false,
                    cx,
                    |s, w, cx| {
                        s.guard(w, cx, |s, _, cx| {
                            s.shell.buffer = None;
                            s.refresh(cx)
                        })
                    },
                ));
            }
            if can_preview {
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
                let key = match &b.original.file {
                    File::Note(n) => format!("note-{}", n.id),
                    File::Code(project) => format!("project-{project}/{}", b.original.path),
                    File::Markdown => b.original.path.clone(),
                };
                preview::render(p, &key, b.input.read(cx).value(), w, cx).into_any_element()
            } else {
                Input::new(&b.input)
                    .disabled(self.shell.working)
                    .h_full()
                    .appearance(false)
                    .into_any_element()
            };
            right = right
                .child(
                    bar.child(
                        ctl("save-text", l.t("保存", "Save"), true, cx, |s, _, cx| {
                            s.save_text(cx)
                        })
                        .debug_selector(|| "save-project-text".into()),
                    ),
                )
                .child(stack().flex_1().child(content))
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
        right
    }
}

fn lucide(name: &str) -> Icon {
    Icon::default().path(format!("lucide/{name}.svg"))
}
fn tool(
    id: impl Into<ElementId>,
    tip: &'static str,
    icon: Icon,
    p: Palette,
    cx: &Context<Studio>,
    action: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .flex_none()
        .size(px(26.))
        .justify_center()
        .cursor_pointer()
        .rounded_sm()
        .text_color(rgb(p.muted))
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip).build(w, cx))
        .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
        .child(icon.size(px(14.)))
        .on_click(cx.listener(move |s, _, w, cx| action(s, w, cx)))
}
